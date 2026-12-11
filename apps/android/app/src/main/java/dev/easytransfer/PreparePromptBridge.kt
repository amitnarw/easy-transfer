package dev.easytransfer

import android.content.Context
import dev.easytransfer.ffi.PrepareHandler
import dev.easytransfer.ffi.PrepareRequest
import kotlinx.coroutines.flow.MutableStateFlow
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/**
 * Bridge between the Rust engine's blocking prepare callback (invoked on
 * the receive thread) and the UI/notification prompt.
 *
 * Flow: engine presents a [PrepareRequest] → if its fingerprint is in the
 * persisted trust store, accept immediately; otherwise publish [pending],
 * block the receive thread on a latch (up to [TIMEOUT_SEC], then reject).
 * The Activity dialog or the service notification actions call [answer].
 * Accepting with "remember" stores the fingerprint as trusted.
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
    private const val KEY_TRUSTED = "trusted_fingerprints"

    @Volatile
    private var appContext: Context? = null

    fun init(context: Context) {
        appContext = context.applicationContext
    }

    override fun onPrepare(request: PrepareRequest): Boolean {
        val ctx = appContext
        val fp = request.senderFingerprint
        if (fp.isNotBlank() && ctx != null && isTrusted(ctx, fp)) {
            return true
        }
        val prompt = Pending(request)
        pending.value = prompt
        val completed = prompt.latch.await(TIMEOUT_SEC, TimeUnit.SECONDS)
        pending.value = null
        val accepted = completed && prompt.answer
        if (accepted && prompt.remember && fp.isNotBlank() && ctx != null) {
            trust(ctx, fp)
        }
        return accepted
    }

    fun answer(accept: Boolean, remember: Boolean = false) {
        val prompt = pending.value ?: return
        prompt.answer = accept
        prompt.remember = remember
        prompt.latch.countDown()
    }

    private fun prefs(ctx: Context) =
        ctx.getSharedPreferences(TransferService.PREFS, Context.MODE_PRIVATE)

    private fun isTrusted(ctx: Context, fingerprint: String): Boolean =
        prefs(ctx).getStringSet(KEY_TRUSTED, null)?.contains(fingerprint) == true

    private fun trust(ctx: Context, fingerprint: String) {
        val set = prefs(ctx).getStringSet(KEY_TRUSTED, null)?.toMutableSet() ?: mutableSetOf()
        if (set.add(fingerprint)) {
            prefs(ctx).edit().putStringSet(KEY_TRUSTED, set).apply()
        }
    }
}
