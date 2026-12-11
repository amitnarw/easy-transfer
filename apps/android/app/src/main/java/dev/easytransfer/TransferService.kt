package dev.easytransfer

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.Uri
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import androidx.documentfile.provider.DocumentFile
import dev.easytransfer.ffi.TransferHandle
import dev.easytransfer.ffi.TransferSnapshot
import dev.easytransfer.ffi.startSend
import dev.easytransfer.ffi.startServeOnce
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import java.io.File

/**
 * Hosts the Rust engine outside the Activity so transfers survive
 * backgrounding/screen-off: `dataSync` foreground service + partial wake
 * lock + high-performance Wi-Fi lock, per docs/11-performance playbook.
 *
 * Intents:
 *  - [ACTION_SERVE]: loop `serveOnce` on :53317 into EXTRA_DIR staging;
 *    after each completion, newly finished files are copied to the user's
 *    SAF receive folder (if picked) and the staging copy is deleted
 *  - [ACTION_SEND]: one blocking `sendFiles(EXTRA_PATH -> EXTRA_PEER)`,
 *    status reported via [status]; service stops itself afterwards unless serving
 *  - stop via `stopService(...)` from the UI
 *
 * Known slice limits: cancel is cooperative, checked between chunks
 * (and while idle-waiting for a connection) — a chunk already in flight
 * finishes first; POST_NOTIFICATIONS is not requested yet, so the FGS
 * notification may be hidden on Android 13+.
 */
class TransferService : Service() {

    companion object {
        const val ACTION_SERVE = "dev.easytransfer.action.SERVE"
        const val ACTION_SEND = "dev.easytransfer.action.SEND"
        const val ACTION_CANCEL = "dev.easytransfer.action.CANCEL"
        const val EXTRA_DIR = "dir"
        const val EXTRA_PATH = "path"
        const val EXTRA_PEER = "peer"
        const val PORT: UShort = 53317u

        /** SharedPreferences holding the user-picked SAF receive folder. */
        const val PREFS = "easytransfer_prefs"
        const val KEY_SAF_TREE = "saf_tree_uri"

        /** Latest engine/service status, collected by the UI log. */
        val status = MutableStateFlow("idle")

        @Volatile
        var serving: Boolean = false
    }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var wakeLock: PowerManager.WakeLock? = null
    private var wifiLock: WifiManager.WifiLock? = null

    @Volatile
    private var currentHandle: TransferHandle? = null

    @Volatile
    private var progressPercent: Int = -1

    @Volatile
    private var lastShownPercent: Int = -1

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        val channel = NotificationChannel(
            "transfers", "Transfers", NotificationManager.IMPORTANCE_LOW
        )
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // Must call startForeground promptly after startForegroundService.
        startForegroundCompat(buildNotification(status.value))
        acquireLocks()
        when (intent?.action) {
            ACTION_SERVE -> {
                val dir = intent.getStringExtra(EXTRA_DIR)
                    ?: File(filesDir, "incoming").absolutePath
                if (!serving) {
                    serving = true
                    scope.launch { serveLoop(dir) }
                }
            }
            ACTION_SEND -> {
                val path = intent.getStringExtra(EXTRA_PATH).orEmpty()
                val peer = intent.getStringExtra(EXTRA_PEER).orEmpty()
                scope.launch {
                    status.value = "Sending ${File(path).name} -> $peer"
                    progressPercent = -1
                    lastShownPercent = -1
                    notifyStatus()
                    try {
                        val handle = startSend(listOf(path), peer)
                        currentHandle = handle
                        val outcome = pollHandle(handle, "Sending")
                        currentHandle = null
                        runCatching { handle.close() }
                        status.value = outcome
                    } catch (t: Throwable) {
                        status.value = "Send failed: ${t.message}"
                    }
                    progressPercent = -1
                    notifyStatus()
                    if (!serving) stopSelf()
                }
            }
            ACTION_CANCEL -> {
                val handle = currentHandle
                if (handle != null) {
                    handle.cancel()
                    status.value = "Cancelling…"
                    notifyStatus()
                } else if (!serving) {
                    stopSelf()
                }
            }
        }
        return START_STICKY
    }

    /** Poll a handle every 500 ms, refreshing status/notification on % change. */
    private suspend fun pollHandle(handle: TransferHandle, verb: String): String {
        while (!handle.isFinished()) {
            updateFromSnapshot(handle.snapshot(), verb)
            delay(500)
        }
        progressPercent = -1
        return handle.outcome()
    }

    private fun updateFromSnapshot(snap: TransferSnapshot, verb: String) {
        if (snap.bytesTotal == 0uL) return
        val percent = (snap.bytesDone * 100uL / snap.bytesTotal).toInt()
        progressPercent = percent
        if (percent == lastShownPercent) return
        lastShownPercent = percent
        status.value =
            "$verb ${snap.currentFile} $percent% " +
                "(${snap.bytesDone / (1024uL * 1024uL)}/${snap.bytesTotal / (1024uL * 1024uL)} MB)"
        notifyStatus()
    }

    private suspend fun serveLoop(dir: String) {
        val dirFile = File(dir).apply { mkdirs() }
        // name -> (size, lastModified); seeded so pre-existing staging files
        // are not copied. A changed signature (new/replaced file) triggers a copy.
        val known = mutableMapOf<String, Pair<Long, Long>>()
        seedKnown(dirFile, known)
        while (true) {
            status.value = "Receiving on :$PORT -> $dir"
            progressPercent = -1
            lastShownPercent = -1
            notifyStatus()
            try {
                val handle = startServeOnce(dir, PORT)
                currentHandle = handle
                val outcome = pollHandle(handle, "Receiving")
                currentHandle = null
                runCatching { handle.close() }
                status.value = if (outcome.startsWith("ok:")) {
                    "Received transfer into $dir"
                } else {
                    "Receive interrupted: $outcome (waiting for retry)"
                }
            } catch (t: Throwable) {
                status.value = "Receive interrupted: ${t.message} (waiting for retry)"
            }
            progressPercent = -1
            notifyStatus()
            copyNewToSaf(dirFile, known)
            delay(500)
        }
    }

    private fun seedKnown(dirFile: File, known: MutableMap<String, Pair<Long, Long>>) {
        dirFile.listFiles()?.filter { it.isFile && isFinalFile(it) }
            ?.forEach { known[it.name] = it.length() to it.lastModified() }
    }

    private fun isFinalFile(f: File): Boolean =
        !f.name.endsWith(".et-partial") && !f.name.endsWith(".et-bitmap")

    /**
     * If the user picked a SAF receive folder, copy each newly completed
     * staging file there (visible in Files/Downloads) and delete the
     * internal copy. On copy failure the staging file is kept and the
     * error is reported via [status]; the signature is still recorded so
     * we don't spin retrying — a resend (new signature) retries the copy.
     */
    private fun copyNewToSaf(dirFile: File, known: MutableMap<String, Pair<Long, Long>>) {
        val treeStr = getSharedPreferences(PREFS, MODE_PRIVATE).getString(KEY_SAF_TREE, null)
            ?: return
        val treeUri = Uri.parse(treeStr)
        val files = dirFile.listFiles()?.filter { it.isFile && isFinalFile(it) } ?: return
        for (file in files) {
            val sig = file.length() to file.lastModified()
            if (known[file.name] == sig) continue
            known[file.name] = sig
            try {
                copyToSaf(file, treeUri)
                known.remove(file.name)
                status.value = "Received ${file.name} -> saved to receive folder"
            } catch (t: Throwable) {
                status.value = "Received ${file.name}; copy to receive folder failed: ${t.message}"
            }
            notifyStatus()
        }
        val present = files.map { it.name }.toSet()
        known.keys.retainAll(present)
    }

    private fun copyToSaf(file: File, treeUri: Uri) {
        val tree = DocumentFile.fromTreeUri(this, treeUri)
            ?: throw IllegalStateException("receive folder unavailable")
        if (!tree.canWrite()) throw IllegalStateException("receive folder not writable")
        tree.findFile(file.name)?.delete()
        val dest = tree.createFile("application/octet-stream", file.name)
            ?: throw IllegalStateException("cannot create ${file.name} in receive folder")
        val out = contentResolver.openOutputStream(dest.uri, "wt")
            ?: throw IllegalStateException("cannot open output for ${file.name}")
        file.inputStream().buffered().use { ins ->
            out.use { outs -> ins.copyTo(outs, 1024 * 1024) }
        }
        file.delete()
    }

    private fun notifyStatus() {
        getSystemService(NotificationManager::class.java)
            .notify(1, buildNotification(status.value))
    }

    private fun buildNotification(text: String): Notification {
        val open = PendingIntent.getActivity(
            this, 0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        return Notification.Builder(this, "transfers")
            .setContentTitle("EasyTransfer")
            .setContentText(text)
            .setSmallIcon(android.R.drawable.stat_sys_upload)
            .setContentIntent(open)
            .setProgress(100, progressPercent.coerceIn(0, 100), progressPercent < 0)
            .setOngoing(true)
            .build()
    }

    private fun startForegroundCompat(notification: Notification) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(1, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        } else {
            startForeground(1, notification)
        }
    }

    private fun acquireLocks() {
        if (wakeLock == null) {
            val pm = getSystemService(PowerManager::class.java)
            wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "EasyTransfer::Wake")
                .apply { setReferenceCounted(false); acquire() }
        }
        if (wifiLock == null) {
            @Suppress("DEPRECATION")
            val wm = getSystemService(WifiManager::class.java)
            @Suppress("DEPRECATION")
            wifiLock = wm.createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "EasyTransferWifi")
                .apply { setReferenceCounted(false); acquire() }
        }
    }

    private fun releaseLocks() {
        wakeLock?.let { if (it.isHeld) it.release() }
        wifiLock?.let { if (it.isHeld) it.release() }
        wakeLock = null
        wifiLock = null
    }

    override fun onDestroy() {
        runCatching { currentHandle?.cancel() }
        scope.cancel()
        serving = false
        status.value = "idle"
        releaseLocks()
        super.onDestroy()
    }
}
