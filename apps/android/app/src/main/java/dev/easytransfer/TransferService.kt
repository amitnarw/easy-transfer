package dev.easytransfer

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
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
import dev.easytransfer.ffi.startSendWan
import dev.easytransfer.ffi.startSendDirect
import dev.easytransfer.ffi.startServeOnceGated
import dev.easytransfer.ffi.startServeWanOnceGated
import dev.easytransfer.ffi.startServeDirectOnceGated
import dev.easytransfer.ffi.initIdentity
import dev.easytransfer.ffi.notifyNetworkChange
import dev.easytransfer.ffi.deviceFingerprint as ffiDeviceFingerprint
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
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
 *  - [ACTION_WAN_SERVE]: loop `startServeWanOnceGated` into the same staging
 *    dir (same staging -> SAF copy pipeline as LAN); [ACTION_WAN_STOP] cancels
 *    only this loop
 *  - [ACTION_WAN_SEND]: one `startSendWan(paths -> room)`, polled like LAN send
 *  - [ACTION_DIRECT_SERVE] / [ACTION_DIRECT_SEND]: like the WAN pair but
 *    via `startServeDirectOnceGated` / `startSendDirect` (P3 Phase 3:
 *    direct iroh with tunnel fallthrough inside the engine); shares the
 *    [wanServing] flag and [ACTION_WAN_STOP] cancels this loop too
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
        const val ACTION_WAN_SERVE = "dev.easytransfer.action.WAN_SERVE"
        const val ACTION_WAN_SEND = "dev.easytransfer.action.WAN_SEND"
        const val ACTION_WAN_STOP = "dev.easytransfer.action.WAN_STOP"
        const val ACTION_DIRECT_SERVE = "dev.easytransfer.action.DIRECT_SERVE"
        const val ACTION_DIRECT_SEND = "dev.easytransfer.action.DIRECT_SEND"
        const val EXTRA_DIR = "dir"
        const val EXTRA_PATH = "path"
        const val EXTRA_PEER = "peer"
        const val EXTRA_PATHS = "paths"
        const val EXTRA_SIGNALING_URL = "signaling_url"
        const val EXTRA_ROOM_HEX = "room_id_hex"
        const val EXTRA_SECRET_HEX = "secret_hex"
        const val PORT: UShort = 53317u

        /** SharedPreferences holding the user-picked SAF receive folder. */
        const val PREFS = "easytransfer_prefs"
        const val KEY_SAF_TREE = "saf_tree_uri"

        /** Intent extra: expected TLS cert fingerprint for a send (absent = none). */
        const val EXTRA_EXPECTED_FP = "expected_fp"

        /** Intent extra: human device name for History (falls back to peer). */
        const val EXTRA_PEER_LABEL = "peer_label"

        /** Pref: expected TLS cert fingerprint pinned for the current peer. */
        const val KEY_EXPECTED_FP = "expected_fp"

        /** Pref: signaling server URL (wss://…), "" = unset. */
        const val KEY_SIGNALING_URL = "signaling_url"

        /** Prefs: pending WAN pairing generated/scanned on this device. */
        const val KEY_WAN_ROOM_HEX = "pending_wan_room_hex"
        const val KEY_WAN_SECRET_HEX = "pending_wan_secret_hex"

        /** Pref: user-visible device alias (absent = Build.MODEL). */
        const val KEY_DEVICE_ALIAS = "device_alias"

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

        /** WAN receive loop running (collected by the UI for Start/Stop state). */
        val wanServing = MutableStateFlow(false)

        /** A WAN send is in flight (collected by the UI). */
        val wanSending = MutableStateFlow(false)

        /**
         * User-visible device name: saved alias pref, else the system
         * device name (e.g. "Nothing Phone (3)"), else the model code.
         * Used for LAN discovery, send prompts and QR payloads so the
         * other device sees the name the owner knows their device by.
         */
        fun deviceAlias(context: Context): String {
            context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                .getString(KEY_DEVICE_ALIAS, null)
                ?.takeIf { it.isNotBlank() }
                ?.let { return it }
            val systemName = runCatching {
                android.provider.Settings.Global.getString(
                    context.contentResolver,
                    android.provider.Settings.Global.DEVICE_NAME,
                )
            }.getOrNull()?.takeIf { it.isNotBlank() && !it.equals("null", ignoreCase = true) }
            if (!systemName.isNullOrBlank()) return systemName
            return Build.MODEL?.takeIf { it.isNotBlank() } ?: "Android"
        }

        @Volatile
        private var cachedFingerprint: String = ""

        /**
         * Initialize the engine identity (idempotent; Rust OnceLock) using
         * app filesDir, then refresh the cached cert fingerprint.
         */
        fun ensureIdentity(context: Context) {
            TransferHistory.init(context)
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
    private var wanHandle: TransferHandle? = null

    private var serveJob: Job? = null
    private var wanServeJob: Job? = null
    private var directServeJob: Job? = null

    /** Serializes staging -> SAF copies when LAN and WAN loops share a dir. */
    private val safCopyLock = Any()

    @Volatile
    private var progressPercent: Int = -1

    @Volatile
    private var lastShownPercent: Int = -1

    /** Last status written to logcat (status changes only). */
    private var lastLoggedStatus: String? = null

    @Volatile
    private var discoveryHandle: DiscoveryHandle? = null

    private var networkCallback: ConnectivityManager.NetworkCallback? = null

    /** Peers found by the one-shot subnet sweep at discovery start. */
    @Volatile
    private var sweepExtra: List<PeerUi> = emptyList()

    private var multicastLock: WifiManager.MulticastLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        // Publish JNI context for iroh DNS first: every direct (iroh)
        // endpoint is bound from this service after onCreate, and a
        // sticky service restart may reach here without any Activity.
        // Idempotent (also called from the activities; no Application
        // subclass exists, so this is the earliest safe hook that
        // covers all entry paths).
        NativeBridge.installOnce(this)
        // Engine identity first (idempotent): discovery/serve/send use it.
        ensureIdentity(this)
        migrateLegacyPrefsOnce()
        PreparePromptBridge.init(applicationContext)
        // Direct-transport endpoints cannot observe network switches
        // from native code (docs/15): forward default-network changes.
        try {
            val cm = getSystemService(ConnectivityManager::class.java)
            val cb = object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) {
                    forwardNetworkChange("available", network)
                }

                override fun onLost(network: Network) {
                    forwardNetworkChange("lost", network)
                }
            }
            networkCallback = cb
            cm.registerDefaultNetworkCallback(cb)
        } catch (t: Throwable) {
            android.util.Log.e("EasyTransfer", "network callback registration failed", t)
        }
        val channel = NotificationChannel(
            "transfers", "Transfers", NotificationManager.IMPORTANCE_LOW
        )
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
    }

    /**
     * Forward a default-network change to the native direct transport.
     * iroh cannot watch Android's network stack from native code
     * (docs/15), so the shell must relay `ConnectivityManager`
     * callbacks. Run off the main thread: rebinding sockets and
     * re-probing paths can take a moment. Logged so scripted trials can
     * prove the callback fired and how many endpoints were notified.
     */
    private fun forwardNetworkChange(what: String, network: Network) {
        android.util.Log.i("EasyTransfer", "network $what: $network")
        Thread {
            val started = System.currentTimeMillis()
            try {
                val count = notifyNetworkChange()
                android.util.Log.i(
                    "EasyTransfer",
                    "network $what: notify done count=$count " +
                        "elapsedMs=${System.currentTimeMillis() - started}"
                )
            } catch (t: Throwable) {
                android.util.Log.e("EasyTransfer", "network $what: notify failed", t)
            }
        }.apply { isDaemon = true }.start()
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
                    serveJob = scope.launch {
                        serveLoop(
                            dir = dir,
                            listeningStatus = "Receiving on :$PORT -> $dir",
                            receivedStatus = "Received transfer into $dir",
                            interruptedPrefix = "Receive interrupted",
                            retryDelayMs = 500,
                            verb = "Receiving",
                            createHandle = {
                                startServeOnceGated(dir, PORT, PreparePromptBridge)
                            },
                            onHandle = { currentHandle = it }
                        )
                    }
                }
            }
            ACTION_WAN_SERVE -> {
                val dir = intent.getStringExtra(EXTRA_DIR)
                    ?: File(filesDir, "incoming").absolutePath
                val signalingUrl = intent.getStringExtra(EXTRA_SIGNALING_URL).orEmpty()
                val roomHex = intent.getStringExtra(EXTRA_ROOM_HEX).orEmpty()
                val secretHex = intent.getStringExtra(EXTRA_SECRET_HEX).orEmpty()
                if (signalingUrl.isBlank() || roomHex.isBlank() || secretHex.isBlank()) {
                    status.value =
                        "WAN receive not configured: missing signaling URL, room or secret"
                    notifyStatus()
                } else if (!wanServing.value) {
                    wanServing.value = true
                    wanServeJob = scope.launch {
                        try {
                            serveLoop(
                                dir = dir,
                                listeningStatus =
                                    "WAN receive listening… pairing room $roomHex",
                                receivedStatus = "WAN received transfer into $dir",
                                interruptedPrefix = "WAN receive interrupted",
                                retryDelayMs = 250,
                                verb = "WAN receiving",
                                createHandle = {
                                    startServeWanOnceGated(
                                        dir, signalingUrl, roomHex, secretHex,
                                        "mobile", deviceAlias(this@TransferService),
                                        PreparePromptBridge
                                    )
                                },
                                onHandle = { h ->
                                    currentHandle = h
                                    wanHandle = h
                                }
                            )
                        } finally {
                            wanServing.value = false
                            wanHandle = null
                        }
                    }
                }
            }
            ACTION_DIRECT_SERVE -> {
                val dir = intent.getStringExtra(EXTRA_DIR)
                    ?: File(filesDir, "incoming").absolutePath
                val signalingUrl = intent.getStringExtra(EXTRA_SIGNALING_URL).orEmpty()
                val roomHex = intent.getStringExtra(EXTRA_ROOM_HEX).orEmpty()
                val secretHex = intent.getStringExtra(EXTRA_SECRET_HEX).orEmpty()
                if (signalingUrl.isBlank() || roomHex.isBlank() || secretHex.isBlank()) {
                    status.value =
                        "Direct receive not configured: missing signaling URL, room or secret"
                    notifyStatus()
                } else if (!wanServing.value) {
                    wanServing.value = true
                    directServeJob = scope.launch {
                        try {
                            serveLoop(
                                dir = dir,
                                listeningStatus =
                                    "Direct receive listening… pairing room $roomHex",
                                receivedStatus = "Direct received transfer into $dir",
                                interruptedPrefix = "Direct receive interrupted",
                                retryDelayMs = 2000,
                                verb = "Direct receiving",
                                createHandle = {
                                    startServeDirectOnceGated(
                                        dir, signalingUrl, roomHex, secretHex,
                                        "mobile", deviceAlias(this@TransferService),
                                        PreparePromptBridge
                                    )
                                },
                                onHandle = { h ->
                                    currentHandle = h
                                    wanHandle = h
                                }
                            )
                        } finally {
                            wanServing.value = false
                            wanHandle = null
                            directServeJob = null
                        }
                    }
                }
            }
            ACTION_WAN_STOP -> {
                wanServing.value = false
                wanServeJob?.cancel()
                wanServeJob = null
                directServeJob?.cancel()
                directServeJob = null
                wanHandle?.let { runCatching { it.cancel() } }
                status.value = "WAN receive stopped"
                notifyStatus()
                if (!serving) stopSelf()
            }
            ACTION_DISCOVER -> {
                startDiscovery()
            }
            ACTION_SEND -> {
                val paths = intent.getStringArrayListExtra(EXTRA_PATHS)
                    ?.takeIf { it.isNotEmpty() }
                    ?: intent.getStringExtra(EXTRA_PATH)
                        ?.takeIf { it.isNotBlank() }
                        ?.let { arrayListOf(it) }
                    ?: arrayListOf()
                val peer = intent.getStringExtra(EXTRA_PEER).orEmpty()
                val peerLabel = intent.getStringExtra(EXTRA_PEER_LABEL)
                    ?.takeIf { it.isNotBlank() } ?: peer
                val expectedFp = intent.getStringExtra(EXTRA_EXPECTED_FP)
                    ?.takeIf { it.isNotBlank() }
                scope.launch {
                    status.value =
                        "Sending ${paths.firstOrNull()?.let { File(it).name } ?: ""} -> $peer"
                    progressPercent = -1
                    lastShownPercent = -1
                    notifyStatus()
                    var sendOk = false
                    try {
                        val handle = startSend(
                            paths, peer,
                            deviceAlias(this@TransferService), expectedFp
                        )
                        currentHandle = handle
                        val outcome = pollHandle(handle, "Sending")
                        currentHandle = null
                        runCatching { handle.close() }
                        sendOk = outcome.startsWith("ok:")
                        status.value = outcome.removePrefix("ok: ")
                    } catch (t: Throwable) {
                        status.value = "Send failed: ${t.message}"
                    }
                    recordSend(paths, peerLabel, sendOk)
                    progressPercent = -1
                    notifyStatus()
                    if (!serving && !wanServing.value) stopSelf()
                }
            }
            ACTION_WAN_SEND -> {
                val paths = intent.getStringArrayListExtra(EXTRA_PATHS)
                    ?: intent.getStringExtra(EXTRA_PATH)
                        ?.takeIf { it.isNotBlank() }
                        ?.let { arrayListOf(it) }
                    ?: arrayListOf()
                val signalingUrl = intent.getStringExtra(EXTRA_SIGNALING_URL).orEmpty()
                val roomHex = intent.getStringExtra(EXTRA_ROOM_HEX).orEmpty()
                val secretHex = intent.getStringExtra(EXTRA_SECRET_HEX).orEmpty()
                val peerLabel = intent.getStringExtra(EXTRA_PEER_LABEL)
                    ?.takeIf { it.isNotBlank() } ?: "Far away device"
                val expectedFp = intent.getStringExtra(EXTRA_EXPECTED_FP)
                    ?.takeIf { it.isNotBlank() }
                if (paths.isEmpty() || signalingUrl.isBlank() ||
                    roomHex.isBlank() || secretHex.isBlank()
                ) {
                    status.value =
                        "WAN send not configured: missing files, signaling URL, room or secret"
                    notifyStatus()
                    recordSend(paths, peerLabel, false)
                    if (!serving && !wanServing.value) stopSelf()
                } else {
                    scope.launch {
                        wanSending.value = true
                        status.value = "WAN sending ${paths.size} file(s) -> room $roomHex"
                        progressPercent = -1
                        lastShownPercent = -1
                        notifyStatus()
                        var sendOk = false
                        try {
                            val handle = startSendWan(
                                paths, signalingUrl, roomHex, secretHex,
                                deviceAlias(this@TransferService), "mobile", expectedFp
                            )
                            currentHandle = handle
                            val outcome = pollHandle(handle, "WAN sending")
                            if (currentHandle === handle) currentHandle = null
                            runCatching { handle.close() }
                            sendOk = outcome.startsWith("ok:")
                            status.value = outcome.removePrefix("ok: ")
                        } catch (t: Throwable) {
                            if (t is CancellationException) throw t
                            status.value = "WAN send failed: ${t.message}"
                        } finally {
                            wanSending.value = false
                        }
                        recordSend(paths, peerLabel, sendOk)
                        progressPercent = -1
                        notifyStatus()
                        if (!serving && !wanServing.value) stopSelf()
                    }
                }
            }
            ACTION_DIRECT_SEND -> {
                val paths = intent.getStringArrayListExtra(EXTRA_PATHS)
                    ?: intent.getStringExtra(EXTRA_PATH)
                        ?.takeIf { it.isNotBlank() }
                        ?.let { arrayListOf(it) }
                    ?: arrayListOf()
                val signalingUrl = intent.getStringExtra(EXTRA_SIGNALING_URL).orEmpty()
                val roomHex = intent.getStringExtra(EXTRA_ROOM_HEX).orEmpty()
                val secretHex = intent.getStringExtra(EXTRA_SECRET_HEX).orEmpty()
                val peerLabel = intent.getStringExtra(EXTRA_PEER_LABEL)
                    ?.takeIf { it.isNotBlank() } ?: "Far away device"
                val expectedFp = intent.getStringExtra(EXTRA_EXPECTED_FP)
                    ?.takeIf { it.isNotBlank() }
                if (paths.isEmpty() || signalingUrl.isBlank() ||
                    roomHex.isBlank() || secretHex.isBlank()
                ) {
                    status.value =
                        "Direct send not configured: missing files, signaling URL, room or secret"
                    notifyStatus()
                    recordSend(paths, peerLabel, false)
                    if (!serving && !wanServing.value) stopSelf()
                } else {
                    scope.launch {
                        wanSending.value = true
                        status.value = "Direct sending ${paths.size} file(s) -> room $roomHex"
                        progressPercent = -1
                        lastShownPercent = -1
                        notifyStatus()
                        var sendOk = false
                        try {
                            val handle = startSendDirect(
                                paths, signalingUrl, roomHex, secretHex,
                                deviceAlias(this@TransferService), "mobile", expectedFp
                            )
                            currentHandle = handle
                            val outcome = pollHandle(handle, "Direct sending")
                            if (currentHandle === handle) currentHandle = null
                            runCatching { handle.close() }
                            sendOk = outcome.startsWith("ok:")
                            status.value = outcome.removePrefix("ok: ")
                        } catch (t: Throwable) {
                            if (t is CancellationException) throw t
                            status.value = "Direct send failed: ${t.message}"
                        } finally {
                            wanSending.value = false
                        }
                        recordSend(paths, peerLabel, sendOk)
                        progressPercent = -1
                        notifyStatus()
                        if (!serving && !wanServing.value) stopSelf()
                    }
                }
            }
            ACTION_PREPARE_ACCEPT -> {
                // Confirm-first-time-only flow: accepting from the
                // notification remembers this device (engine trust store),
                // so later files arrive without a prompt.
                PreparePromptBridge.answer(true, remember = true)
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
                } else if (!serving && !wanServing.value) {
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

    /**
     * Receive loop shared by LAN ([ACTION_SERVE]) and WAN ([ACTION_WAN_SERVE]):
     * [createHandle] makes one gated one-shot handle into the staging [dir];
     * on completion the same staging -> SAF copy pipeline runs. Job
     * cancellation (WAN stop / service destroy) exits via [CancellationException].
     */
    private suspend fun serveLoop(
        dir: String,
        listeningStatus: String,
        receivedStatus: String,
        interruptedPrefix: String,
        retryDelayMs: Long,
        verb: String,
        createHandle: () -> TransferHandle,
        onHandle: (TransferHandle?) -> Unit
    ) {
        val dirFile = File(dir).apply { mkdirs() }
        // name -> (size, lastModified); seeded so pre-existing staging files
        // are not copied. A changed signature (new/replaced file) triggers a copy.
        val known = mutableMapOf<String, Pair<Long, Long>>()
        seedKnown(dirFile, known)
        while (true) {
            status.value = listeningStatus
            progressPercent = -1
            lastShownPercent = -1
            notifyStatus()
            // History journal: snapshot staging before this cycle so
            // files that land are attributed to this transfer, and
            // reset the prepare journal so idle/probe cycles (no
            // sender ever presented) record nothing.
            val beforeSigs = stagingSigs(dirFile)
            PreparePromptBridge.resetLastPrepare()
            var arrived: List<Pair<String, Long>> = emptyList()
            var settledOk = false
            var failSnap: TransferSnapshot? = null
            try {
                val handle = createHandle()
                onHandle(handle)
                val outcome = pollHandle(handle, verb)
                failSnap = runCatching { handle.snapshot() }.getOrNull()
                onHandle(null)
                runCatching { handle.close() }
                settledOk = outcome.startsWith("ok:")
                if (settledOk) {
                    // Capture arrivals BEFORE the SAF copy below may
                    // delete the staging copies.
                    arrived = dirFile.listFiles()
                        ?.filter {
                            it.isFile && isFinalFile(it) &&
                                beforeSigs[it.name] != (it.length() to it.lastModified())
                        }
                        ?.map { it.name to it.length() }
                        ?: emptyList()
                }
                status.value = if (settledOk) {
                    receivedStatus
                } else {
                    "$interruptedPrefix: $outcome (waiting for retry)"
                }
            } catch (t: Throwable) {
                if (t is CancellationException) throw t
                onHandle(null)
                status.value = "$interruptedPrefix: ${t.message} (waiting for retry)"
            }
            progressPercent = -1
            notifyStatus()
            synchronized(safCopyLock) { copyNewToSaf(dirFile, known) }
            recordReceive(dirFile, settledOk, arrived, failSnap)
            delay(retryDelayMs)
        }
    }

    private fun seedKnown(dirFile: File, known: MutableMap<String, Pair<Long, Long>>) {
        dirFile.listFiles()?.filter { it.isFile && isFinalFile(it) }
            ?.forEach { known[it.name] = it.length() to it.lastModified() }
    }

    /** name -> (size, lastModified) for final staging files (history diff). */
    private fun stagingSigs(dirFile: File): Map<String, Pair<Long, Long>> =
        dirFile.listFiles()?.filter { it.isFile && isFinalFile(it) }
            ?.associate { it.name to (it.length() to it.lastModified()) }
            ?: emptyMap()

    /** Journal a settled send (completed or failed) into History. */
    private fun recordSend(paths: List<String>, peerLabel: String, ok: Boolean) {
        if (paths.isEmpty()) return
        TransferHistory.add(
            HistoryEntry(
                ts = System.currentTimeMillis(),
                direction = "sent",
                ok = ok,
                peer = peerLabel,
                files = paths.map { File(it).name },
                totalBytes = paths.sumOf { runCatching { File(it).length() }.getOrDefault(0L) },
            ),
        )
    }

    /**
     * Journal a settled receive cycle. Completed transfers record the
     * files that actually landed (prepare-request names as fallback
     * when the staging diff is empty, e.g. a resumed file replacing
     * itself). Failed/rejected attempts record only when a sender
     * really presented (prepare seen, or the engine was mid-file) —
     * idle probe cycles stay out of History.
     */
    private fun recordReceive(
        dirFile: File,
        ok: Boolean,
        arrived: List<Pair<String, Long>>,
        snap: TransferSnapshot?,
    ) {
        val alias = PreparePromptBridge.lastSenderAlias
            .ifBlank { PreparePromptBridge.lastSenderPeer }
            .ifBlank { "Other device" }
        if (ok) {
            val files = when {
                arrived.isNotEmpty() -> arrived
                PreparePromptBridge.prepareSeen -> PreparePromptBridge.lastFiles
                else -> emptyList()
            }
            if (files.isEmpty()) return
            TransferHistory.add(
                HistoryEntry(
                    ts = System.currentTimeMillis(),
                    direction = "received",
                    ok = true,
                    peer = alias,
                    files = files.map { it.first },
                    totalBytes = files.sumOf { it.second },
                    dest = dirFile.absolutePath,
                ),
            )
            return
        }
        val hadActivity = PreparePromptBridge.prepareSeen ||
            (snap != null && (snap.bytesTotal > 0uL || snap.currentFile.isNotBlank()))
        if (!hadActivity) return
        val files = when {
            PreparePromptBridge.lastFiles.isNotEmpty() -> PreparePromptBridge.lastFiles
            snap?.currentFile?.isNotBlank() == true ->
                listOf(snap.currentFile to snap.bytesTotal.toLong())
            else -> emptyList()
        }
        TransferHistory.add(
            HistoryEntry(
                ts = System.currentTimeMillis(),
                direction = "received",
                ok = false,
                peer = alias,
                files = files.map { it.first },
                totalBytes = maxOf(
                    PreparePromptBridge.lastTotalBytes,
                    files.sumOf { it.second },
                ),
                dest = dirFile.absolutePath,
            ),
        )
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
        val text = status.value
        if (text != lastLoggedStatus) {
            lastLoggedStatus = text
            android.util.Log.i("EasyTransfer", "status: $text")
        }
        progress.value = if (progressPercent < 0) -1f else progressPercent / 100f
        getSystemService(NotificationManager::class.java)
            .notify(1, buildNotification(text))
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
        val handle = startDiscovery(deviceAlias(this@TransferService), "mobile")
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

    /**
     * Plain-words notification title/body for an internal status line.
     * The internal [status] text is written for logs and Advanced
     * tools — it carries ports, absolute paths and room ids, and must
     * never reach the notification shade. Anything unrecognised
     * falls back to a generic line instead of the raw text.
     */
    private fun notificationTitleBody(text: String): Pair<String, String> {
        val lower = text.lowercase()
        val progress =
            Regex("^(?:WAN |Direct )?(Sending|Receiving) (.+) (\\d+)% \\(").find(text)
        return when {
            progress != null -> {
                val fileName = progress.groupValues[2]
                    .substringAfterLast('/')
                    .substringAfterLast('\\')
                val pct = progress.groupValues[3]
                val title = if (progress.groupValues[1] == "Sending") {
                    "Sending…"
                } else {
                    "Receiving…"
                }
                title to if (fileName.isBlank()) "$pct% done" else "$fileName · $pct%"
            }
            lower.contains("interrupted") || lower.contains("listening") ||
                lower.startsWith("receiving on") ->
                "Waiting for files" to "EasyTransfer is ready to receive."
            lower.contains("failed") || lower.contains("error") ||
                lower.contains("not configured") || lower.contains("unavailable") ->
                "Something went wrong" to "Open EasyTransfer to try again."
            lower.contains("discovering") ->
                "EasyTransfer" to "Looking for nearby devices…"
            lower.startsWith("received ") && lower.contains("-> saved") -> {
                val name = Regex("^Received (.+?) ->").find(text)?.groupValues?.get(1)
                    ?.substringAfterLast('/')
                    ?.substringAfterLast('\\')
                "Done" to (name?.let { "$it is saved." } ?: "Your file is saved.")
            }
            lower.contains("received transfer into") ->
                "Done" to "Your file is saved."
            lower.startsWith("sent ") || lower.startsWith("done") ||
                lower.contains("complete") ->
                "Done" to "Your file was sent."
            lower.contains("cancelling") || lower.contains("stopped") ->
                "EasyTransfer" to "Ready when you are."
            lower.contains("sending") ->
                "Sending…" to "Sending your file…"
            lower.contains("receiving") ->
                "Receiving…" to "Receiving your file…"
            text.isBlank() || text == "idle" ->
                "EasyTransfer" to "Ready when you are."
            else -> "EasyTransfer" to "Working…"
        }
    }

    private fun buildNotification(text: String): Notification {
        val open = PendingIntent.getActivity(
            this, 0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        val prompt = PreparePromptBridge.pending.value
        // Notification wording is plain words only (see
        // [notificationTitleBody]); the raw internal status line
        // stays in logs/Advanced tools where it belongs.
        val (title, body) = if (prompt != null) {
            val who = prompt.request.senderAlias.ifBlank { "A nearby device" }
            "Receive files?" to "$who wants to send you files."
        } else {
            notificationTitleBody(text)
        }
        val builder = Notification.Builder(this, "transfers")
            .setContentTitle(title)
            .setContentText(body)
            .setSmallIcon(R.drawable.et_logo_notification)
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
                Notification.Action.Builder(android.R.drawable.stat_sys_download, "Allow", acceptPi).build()
            )
            builder.addAction(
                Notification.Action.Builder(android.R.drawable.stat_sys_upload, "No", rejectPi).build()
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
        runCatching { wanHandle?.cancel() }
        wanServeJob?.cancel()
        serveJob?.cancel()
        stopDiscovery()
        networkCallback?.let {
            runCatching {
                getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(it)
            }
        }
        networkCallback = null
        scope.cancel()
        serving = false
        wanServing.value = false
        wanSending.value = false
        status.value = "idle"
        releaseLocks()
        super.onDestroy()
    }
}
