package dev.easytransfer

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import dev.easytransfer.ffi.sendFiles
import dev.easytransfer.ffi.serveOnce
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
 *  - [ACTION_SERVE]: loop `serveOnce` on :53317 into EXTRA_DIR (after each
 *    transfer, loops — completion hook for SAF copy lands with SAF work)
 *  - [ACTION_SEND]: one blocking `sendFiles(EXTRA_PATH -> EXTRA_PEER)`,
 *    status reported via [status]; service stops itself afterwards unless serving
 *  - stop via `stopService(...)` from the UI
 *
 * Known slice limits: cancelling the scope cannot interrupt a blocking
 * Rust call already in flight (engine cancel token pending); POST_NOTIFICATIONS
 * is not requested yet, so the FGS notification may be hidden on Android 13+.
 */
class TransferService : Service() {

    companion object {
        const val ACTION_SERVE = "dev.easytransfer.action.SERVE"
        const val ACTION_SEND = "dev.easytransfer.action.SEND"
        const val EXTRA_DIR = "dir"
        const val EXTRA_PATH = "path"
        const val EXTRA_PEER = "peer"
        const val PORT: UShort = 53317u

        /** Latest engine/service status, collected by the UI log. */
        val status = MutableStateFlow("idle")

        @Volatile
        var serving: Boolean = false
    }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var wakeLock: PowerManager.WakeLock? = null
    private var wifiLock: WifiManager.WifiLock? = null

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
                    notifyStatus()
                    try {
                        val s = sendFiles(listOf(path), peer)
                        status.value =
                            "Sent ${s.bytesSent} bytes (chunks=${s.chunksSent}, " +
                                "skippedResume=${s.chunksSkippedResume})"
                    } catch (t: Throwable) {
                        status.value = "Send failed: ${t.message}"
                    }
                    notifyStatus()
                    if (!serving) stopSelf()
                }
            }
        }
        return START_STICKY
    }

    private suspend fun serveLoop(dir: String) {
        File(dir).mkdirs()
        while (true) {
            status.value = "Receiving on :$PORT -> $dir"
            notifyStatus()
            try {
                serveOnce(dir, PORT)
                status.value = "Received transfer into $dir"
            } catch (t: Throwable) {
                status.value = "Receive interrupted: ${t.message} (waiting for retry)"
            }
            notifyStatus()
            delay(500)
        }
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
        scope.cancel()
        serving = false
        status.value = "idle"
        releaseLocks()
        super.onDestroy()
    }
}
