package dev.pages.kokofeed

import android.content.Context
import android.util.Log
import uniffi.kokofeed_ffi.androidTlsProblem

/**
 * Android checks certificates in Java, so the TLS library has to meet the JVM once before the app
 * makes its first request. Without this every HTTPS call fails before it is sent.
 */
object Tls {
    private var problem: String? = null

    /** Null when the verifier is ready, otherwise one sentence for the person using the app. */
    fun start(context: Context): String? {
        if (problem != null) return problem
        val ready = try {
            // The bindings load this too, but only when they are first touched, and this call
            // comes before that.
            System.loadLibrary("kokofeed_ffi")
            nativeStart(context.applicationContext)
        } catch (e: Throwable) {
            Log.w("kokofeed", "tls verifier: ${e.message}")
            false
        }
        if (!ready) {
            androidTlsProblem()?.let { Log.w("kokofeed", "tls verifier: $it") }
            problem = "This build cannot check a server's certificate, so signing in will not work."
        }
        return problem
    }

    private external fun nativeStart(context: Context): Boolean
}
