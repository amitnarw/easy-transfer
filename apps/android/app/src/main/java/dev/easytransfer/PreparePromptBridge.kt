package dev.easytransfer

import android.content.Context
import dev.easytransfer.ffi.PrepareHandler
import dev.easytransfer.ffi.PrepareRequest
import dev.easytransfer.ffi.trustAdd
import dev.easytransfer.ffi.trustIsTrusted
import kotlinx.coroutines.flow.MutableStateFlow
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/**
 * Bridge between the Rust engine's blocking prepare callback (invoked on
 * the receive thread) and the UI/notification prompt.
 *
 * Flow: engine presents a [PrepareRequest] (its senderFingerprint is now
 * the TLS-authenticated cert fingerprint) → if it is in the engine trust
 * store, accept immediately; otherwise publish [pending], block the
 * receive thread on a latch (up to [TIMEOUT_SEC], then reject).
 * The Activity dialog or the service notification actions call [answer].
 * Accepting with "remember" records the fingerprint as trusted in the
 * engine trust store.
 */
object PreparePromptBridge : PrepareHandler {

    class Pending(val request: PrepareRequest) {
        val latch = CountDownLatch(1)

        @Volatile
        var answer: Boolean = false

        @Volatile
        var remember: Boolean = false
    }

    val pending = MutableStateFlow<Pending?>(null)

    // Last prepare request seen, for the transfer-history journal: the
    // receive loop reads these after the transfer settles (the prepare
    // callback itself runs before any bytes land). Reset per serve
    // cycle via [resetLastPrepare] so probe/idle cycles record nothing.
    @Volatile
    var lastSenderAlias: String = ""
        private set

    @Volatile
    var lastSenderPeer: String = ""
        private set

    /** (name, size) pairs from the last prepare request. */
    @Volatile
    var lastFiles: List<Pair<String, Long>> = emptyList()
        private set

    @Volatile
    var lastTotalBytes: Long = 0L
        private set

    @Volatile
    var prepareSeen: Boolean = false
        private set

    @Volatile
    var prepareAccepted: Boolean = false
        private set

    fun resetLastPrepare() {
        lastSenderAlias = ""
        lastSenderPeer = ""
        lastFiles = emptyList()
        lastTotalBytes = 0L
        prepareSeen = false
        prepareAccepted = false
    }

    private const val TIMEOUT_SEC = 120L

    @Suppress("UNUSED_PARAMETER")
    fun init(context: Context) {
        // No-op retained for the existing call site: identity/trust now
        // live in the engine (TransferService calls initIdentity first).
    }

    override fun onPrepare(request: PrepareRequest): Boolean {
        // Journal the request first (all paths): the receive loop uses
        // it to name the other device + files in History.
        lastSenderAlias = request.senderAlias
        lastSenderPeer = request.peer
        lastFiles = request.files.map { it.name to it.size.toLong() }
        lastTotalBytes = request.totalBytes.toLong()
        prepareSeen = true
        val fp = request.senderFingerprint
        if (fp.isNotBlank() && isTrusted(fp)) {
            prepareAccepted = true
            return true
        }
        val prompt = Pending(request)
        pending.value = prompt
        val completed = prompt.latch.await(TIMEOUT_SEC, TimeUnit.SECONDS)
        pending.value = null
        val accepted = completed && prompt.answer
        prepareAccepted = accepted
        if (accepted && prompt.remember && fp.isNotBlank()) {
            trust(fp, request.senderAlias)
        }
        return accepted
    }

    fun answer(accept: Boolean, remember: Boolean = false) {
        val prompt = pending.value ?: return
        prompt.answer = accept
        prompt.remember = remember
        prompt.latch.countDown()
    }

    private fun isTrusted(fingerprint: String): Boolean =
        runCatching { trustIsTrusted(fingerprint) }.getOrDefault(false)

    private fun trust(fingerprint: String, alias: String) {
        runCatching { trustAdd(fingerprint, alias, "prompt") }
    }
}
