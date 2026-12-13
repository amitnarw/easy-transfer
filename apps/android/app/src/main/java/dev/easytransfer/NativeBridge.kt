package dev.easytransfer

import android.content.Context
import android.util.Log

/**
 * Publishes the JVM + Application context to the Rust engine so iroh's
 * default `DnsResolver` can read system DNS servers via JNI on Android
 * (P3 hardening, docs/15). Without this, `ndk_context` is uninitialized
 * and the resolver silently falls back to hardcoded nameservers via a
 * panic-unwind — which breaks under `panic = "abort"` profiles and
 * ignores the actual network's DNS.
 *
 * The Rust half is `Java_dev_easytransfer_NativeBridge_installIrohContext`
 * in core/transfer-ffi (jni crate). It promotes the context to a global
 * ref (leaked for the process lifetime, as `ndk_context` requires) and
 * calls `iroh::dns::install_android_jni_context`. Both sides are
 * once-only: this object dedupes callers, Rust guards with an atomic
 * (the underlying `ndk_context::initialize_android_context` asserts
 * not-yet-initialized, so a second install would panic).
 *
 * This is deliberately not `JNI_OnLoad`'s reserved argument: the
 * UniFFI library is loaded via JNA and exports no `JNI_OnLoad`; the
 * explicit Kotlin-passed global ref is the designed route.
 *
 * Call [installOnce] at the earliest app startup point, before any
 * iroh endpoint is bound (see call sites in MainActivity/TvActivity/
 * TransferService). Failures are logged, not fatal: DNS falls back to
 * the old behaviour instead of crashing startup.
 */
object NativeBridge {

    init {
        // Load the engine library up front so the external fun below
        // resolves even when this runs before the first UniFFI (JNA)
        // call. loadLibrary is idempotent per classloader; if JNA
        // already loaded it, this is a no-op. Failure here (e.g. a
        // stale .so without the symbol) surfaces in installOnce().
        runCatching { System.loadLibrary("uniffi_transfer_ffi") }
            .onFailure { Log.w(TAG, "pre-load of uniffi_transfer_ffi failed", it) }
    }

    @JvmStatic
    private external fun installIrohContext(context: Context)

    @Volatile
    private var installed = false

    /**
     * Install the JNI context from any [Context] (its applicationContext
     * is what gets published). Idempotent and thread-safe; safe to call
     * from every entry point's onCreate.
     */
    @Synchronized
    fun installOnce(context: Context) {
        if (installed) return
        try {
            installIrohContext(context.applicationContext)
            installed = true
            Log.i(TAG, "iroh Android JNI context installed")
        } catch (t: Throwable) {
            Log.w(
                TAG,
                "iroh Android JNI context install failed; " +
                    "DNS resolver will use fallback nameservers",
                t
            )
        }
    }

    private const val TAG = "EasyTransfer"
}
