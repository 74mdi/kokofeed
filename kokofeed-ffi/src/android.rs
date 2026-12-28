//! Android checks certificates in Java, so the TLS library has to meet the JVM once before the
//! first request. Kotlin calls `nativeStart` and, when that fails, asks `android_tls_problem` for
//! the library's own words to put in the log.

use std::sync::Mutex;

/// What the certificate library said when it could not start, if it could not.
static PROBLEM: Mutex<Option<String>> = Mutex::new(None);

/// The library's own words, for the log. Empty when the verifier started or was never asked.
#[uniffi::export]
pub fn android_tls_problem() -> Option<String> {
    PROBLEM.lock().ok().and_then(|slot| slot.clone())
}

#[cfg(target_os = "android")]
mod jvm {
    use jni::objects::JObject;
    use jni::sys::{jboolean, JNI_FALSE, JNI_TRUE};
    use jni::{EnvUnowned, Outcome};

    use super::PROBLEM;

    /// `external fun nativeStart(context: Context)` of `dev.pages.kokofeed.Tls`.
    ///
    /// Returns true when the verifier is ready. Only the application context is kept, so an
    /// activity is not held on to.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_pages_kokofeed_Tls_nativeStart<'local>(
        mut env: EnvUnowned<'local>,
        _this: JObject<'local>,
        context: JObject<'local>,
    ) -> jboolean {
        let answer = env
            .with_env(|env| rustls_platform_verifier::android::init_with_env(env, context))
            .into_outcome();
        match answer {
            Outcome::Ok(()) => JNI_TRUE,
            Outcome::Err(e) => {
                record(e.to_string());
                JNI_FALSE
            }
            Outcome::Panic(_) => {
                record("the certificate library stopped while starting".to_string());
                JNI_FALSE
            }
        }
    }

    /// Keeps the library's own words for the Kotlin side to put in the log.
    fn record(problem: String) {
        if let Ok(mut slot) = PROBLEM.lock() {
            *slot = Some(problem);
        }
    }
}
