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

    private const val TIMEOUT_SEC = 120L

    @Suppress("UNUSED_PARAMETER")
    fun init(context: Context) {
        // No-op retained for the existing call site: identity/trust now
        // live in the engine (TransferService calls initIdentity first).
    }

    override fun onPrepare(request: PrepareRequest): Boolean {
        val fp = request.senderFingerprint
        if (fp.isNotBlank() && isTrusted(fp)) {
            return true
        }
        val prompt = Pending(request)
        pending.value = prompt
        val completed = prompt.latch.await(TIMEOUT_SEC, TimeUnit.SECONDS)
        pending.value = null
        val accepted = completed && prompt.answer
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
