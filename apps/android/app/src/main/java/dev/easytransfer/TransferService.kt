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
import dev.easytransfer.ffi.DiscoveryHandle
import dev.easytransfer.ffi.TransferHandle
import dev.easytransfer.ffi.TransferSnapshot
import dev.easytransfer.ffi.startDiscovery
import dev.easytransfer.ffi.sweepPeers
import dev.easytransfer.ffi.startSend
import dev.easytransfer.ffi.startServeOnceGated
import dev.easytransfer.ffi.initIdentity
import dev.easytransfer.ffi.deviceFingerprint as ffiDeviceFingerprint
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
/** One discovered peer as shown in the UI peer-picker. */
data class PeerUi(val label: String, val address: String, val fingerprint: String = "")

class TransferService : Service() {

    companion object {
        const val ACTION_SERVE = "dev.easytransfer.action.SERVE"
        const val ACTION_SEND = "dev.easytransfer.action.SEND"
        const val ACTION_CANCEL = "dev.easytransfer.action.CANCEL"
        const val ACTION_DISCOVER = "dev.easytransfer.action.DISCOVER"
        const val ACTION_PREPARE_ACCEPT = "dev.easytransfer.action.PREPARE_ACCEPT"
        const val ACTION_PREPARE_REJECT = "dev.easytransfer.action.PREPARE_REJECT"
        const val EXTRA_DIR = "dir"
        const val EXTRA_PATH = "path"
        const val EXTRA_PEER = "peer"
        const val PORT: UShort = 53317u

        /** SharedPreferences holding the user-picked SAF receive folder. */
        const val PREFS = "easytransfer_prefs"
        const val KEY_SAF_TREE = "saf_tree_uri"

        /** Intent extra: expected TLS cert fingerprint for a send (absent = none). */
        const val EXTRA_EXPECTED_FP = "expected_fp"

        /** Pref: expected TLS cert fingerprint pinned for the current peer. */
        const val KEY_EXPECTED_FP = "expected_fp"

        // Legacy pre-TLS keys, backed up once by migrateLegacyPrefsOnce().
        private const val KEY_DEVICE_ID_LEGACY = "device_id"
        private const val KEY_DEVICE_ID_PRETLS_V1 = "device_id_pretls_v1"
        private const val KEY_TRUSTED_LEGACY = "trusted_fingerprints"
        private const val KEY_TRUSTED_PRETLS_V1 = "trusted_fingerprints_pretls_v1"
        private const val KEY_PRETLS_MIGRATED = "pretls_migration_v1_done"

        /** Latest engine/service status, collected by the UI log. */
        val status = MutableStateFlow("idle")

        /** Discovered LAN peers (discovery handle polls update this). */
        val peers = MutableStateFlow<List<PeerUi>>(emptyList())

        /** Transfer progress 0f..1f, or -1f when idle/indeterminate. */
        val progress = MutableStateFlow(-1f)

        @Volatile
        var serving: Boolean = false

        @Volatile
        private var cachedFingerprint: String = ""

        /**
         * Initialize the engine identity (idempotent; Rust OnceLock) using
         * app filesDir, then refresh the cached cert fingerprint.
         */
        fun ensureIdentity(context: Context) {
            runCatching { initIdentity(context.filesDir.absolutePath) }
            runCatching { ffiDeviceFingerprint() }.onSuccess {
                if (it.isNotBlank()) cachedFingerprint = it
            }
        }

        /** Engine cert fingerprint ("" until identity init succeeds). */
        fun deviceFingerprintStatic(context: Context): String {
            if (cachedFingerprint.isBlank()) ensureIdentity(context)
            return cachedFingerprint
        }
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

    @Volatile
    private var discoveryHandle: DiscoveryHandle? = null

    /** Peers found by the one-shot subnet sweep at discovery start. */
    @Volatile
    private var sweepExtra: List<PeerUi> = emptyList()

    private var multicastLock: WifiManager.MulticastLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        // Engine identity first (idempotent): discovery/serve/send use it.
        ensureIdentity(this)
        migrateLegacyPrefsOnce()
        PreparePromptBridge.init(applicationContext)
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
                startDiscovery()
                if (!serving) {
                    serving = true
                    scope.launch { serveLoop(dir) }
                }
            }
            ACTION_DISCOVER -> {
                startDiscovery()
            }
            ACTION_SEND -> {
                val path = intent.getStringExtra(EXTRA_PATH).orEmpty()
                val peer = intent.getStringExtra(EXTRA_PEER).orEmpty()
                val expectedFp = intent.getStringExtra(EXTRA_EXPECTED_FP)
                    ?.takeIf { it.isNotBlank() }
                scope.launch {
                    status.value = "Sending ${File(path).name} -> $peer"
                    progressPercent = -1
                    lastShownPercent = -1
                    notifyStatus()
                    try {
                        val handle = startSend(
                            listOf(path), peer,
                            Build.MODEL ?: "Android", expectedFp
                        )
                        currentHandle = handle
                        val outcome = pollHandle(handle, "Sending")
                        currentHandle = null
                        runCatching { handle.close() }
                        status.value = outcome.removePrefix("ok: ")
                    } catch (t: Throwable) {
                        status.value = "Send failed: ${t.message}"
                    }
                    progressPercent = -1
                    notifyStatus()
                    if (!serving) stopSelf()
                }
            }
            ACTION_PREPARE_ACCEPT -> {
                PreparePromptBridge.answer(true, remember = false)
            }
            ACTION_PREPARE_REJECT -> {
                PreparePromptBridge.answer(false, remember = false)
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
            if (PreparePromptBridge.pending.value != null) {
                // Prompt is waiting on this receive thread: refresh the
                // notification (with Accept/Reject actions) until answered.
                notifyStatus()
            } else {
                updateFromSnapshot(handle.snapshot(), verb)
            }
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
                val handle = startServeOnceGated(dir, PORT, PreparePromptBridge)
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
        progress.value = if (progressPercent < 0) -1f else progressPercent / 100f
        getSystemService(NotificationManager::class.java)
            .notify(1, buildNotification(status.value))
    }

    /**
     * One-time pre-TLS prefs migration: back the legacy UUID device id and
     * trusted-fingerprint set up under *_pretls_v1 keys, then remove the
     * originals (identity/trust now live in the engine). Guarded by a flag
     * pref so it runs only once.
     */
    private fun migrateLegacyPrefsOnce() {
        val prefs = getSharedPreferences(PREFS, MODE_PRIVATE)
        if (prefs.getBoolean(KEY_PRETLS_MIGRATED, false)) return
        val editor = prefs.edit()
        prefs.getString(KEY_DEVICE_ID_LEGACY, null)?.let {
            editor.putString(KEY_DEVICE_ID_PRETLS_V1, it)
            editor.remove(KEY_DEVICE_ID_LEGACY)
        }
        prefs.getStringSet(KEY_TRUSTED_LEGACY, null)?.let {
            editor.putStringSet(KEY_TRUSTED_PRETLS_V1, HashSet(it))
            editor.remove(KEY_TRUSTED_LEGACY)
        }
        editor.putBoolean(KEY_PRETLS_MIGRATED, true).apply()
    }

    /** Start announce+listen (idempotent) and hold the MulticastLock. */
    private fun startDiscovery() {
        if (discoveryHandle?.isRunning() == true) return
        acquireMulticastLock()
        val handle = startDiscovery(Build.MODEL ?: "Android", "mobile")
        discoveryHandle = handle
        status.value = "Discovering peers…"
        notifyStatus()
        scope.launch {
            while (handle.isRunning()) {
                val fromDiscovery = handle.peers().map {
                    PeerUi("${it.alias} (${it.deviceType})", "${it.ip}:${it.port}", it.fingerprint)
                }
                val list = (fromDiscovery + sweepExtra).distinctBy { it.address }
                if (list != peers.value) peers.value = list
                delay(1000)
            }
        }
        // One-shot subnet sweep as multicast/mDNS fallback (merges into list).
        scope.launch {
            try {
                val found = sweepPeers()
                if (found.isNotEmpty()) {
                    sweepExtra = found.map {
                        PeerUi("${it.alias} (${it.deviceType})", "${it.ip}:${it.port}", it.fingerprint)
                    }
                }
            } catch (t: Throwable) {
                // Sweep is best-effort; discovery continues regardless.
            }
        }
    }

    private fun stopDiscovery() {
        discoveryHandle?.let {
            if (it.isRunning()) it.stop()
            runCatching { it.close() }
        }
        discoveryHandle = null
        sweepExtra = emptyList()
        releaseMulticastLock()
        peers.value = emptyList()
    }

    private fun acquireMulticastLock() {
        if (multicastLock != null) return
        @Suppress("DEPRECATION")
        val wm = getSystemService(WifiManager::class.java)
        @Suppress("DEPRECATION")
        multicastLock = wm.createMulticastLock("EasyTransferDiscovery")
            .apply { setReferenceCounted(false); acquire() }
    }

    private fun releaseMulticastLock() {
        multicastLock?.let { if (it.isHeld) it.release() }
        multicastLock = null
    }

    private fun buildNotification(text: String): Notification {
        val open = PendingIntent.getActivity(
            this, 0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        val prompt = PreparePromptBridge.pending.value
        val builder = Notification.Builder(this, "transfers")
            .setContentTitle(if (prompt != null) "EasyTransfer — confirm receive" else "EasyTransfer")
            .setContentText(
                prompt?.let {
                    val from = it.request.senderAlias.ifBlank { it.request.peer }
                    "Accept ${it.request.files.size} file(s) from $from?"
                } ?: text
            )
            .setSmallIcon(android.R.drawable.stat_sys_upload)
            .setContentIntent(open)
            .setProgress(100, progressPercent.coerceIn(0, 100), progressPercent < 0)
            .setOngoing(true)
        if (prompt != null) {
            val acceptPi = PendingIntent.getService(
                this, 10,
                Intent(this, TransferService::class.java).setAction(ACTION_PREPARE_ACCEPT),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )
            val rejectPi = PendingIntent.getService(
                this, 11,
                Intent(this, TransferService::class.java).setAction(ACTION_PREPARE_REJECT),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )
            builder.addAction(
                Notification.Action.Builder(android.R.drawable.stat_sys_download, "Accept", acceptPi).build()
            )
            builder.addAction(
                Notification.Action.Builder(android.R.drawable.stat_sys_upload, "Reject", rejectPi).build()
            )
        }
        return builder.build()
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
        stopDiscovery()
        scope.cancel()
        serving = false
        status.value = "idle"
        releaseLocks()
        super.onDestroy()
    }
}
