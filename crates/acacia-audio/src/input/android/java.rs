use jni::Env;
use jni::objects::{Global, JObject, JString};

use super::super::permission::android::with_activity;

pub(super) fn call<'local, T>(
    env: &mut Env<'local>,
    operation: impl FnOnce(&mut Env<'local>) -> jni::errors::Result<T>,
) -> Result<T, String> {
    operation(env).map_err(|error| {
        let exception = env.exception_occurred();
        env.exception_clear();
        let detail = exception.and_then(|exception| {
            let result = env.call_method(
                exception,
                jni::jni_str!("toString"),
                jni::jni_sig!("()Ljava/lang/String;"),
                &[],
            );
            let result = result.and_then(|value| value.l()).and_then(|value| {
                Ok(JString::cast_local(env, value)?
                    .mutf8_chars(env)?
                    .to_str()
                    .into_owned())
            });
            env.exception_clear();
            result.ok()
        });
        format!(
            "Android audio: {}",
            detail.unwrap_or_else(|| error.to_string())
        )
    })
}

/// AudioRecord and AudioEffect both require release(), independently of the
/// lifetime of their JNI reference. This guard also handles partial opens.
pub(super) struct Resource(pub Global<JObject<'static>>);

impl Resource {
    pub(super) fn new(env: &mut Env<'_>, object: JObject<'_>) -> Result<Self, String> {
        match call(env, |env| env.new_global_ref(&object)) {
            Ok(global) => Ok(Self(global)),
            Err(error) => {
                let _ = call(env, |env| {
                    env.call_method(&object, jni::jni_str!("release"), jni::jni_sig!("()V"), &[])
                        .map(|_| ())
                });
                Err(error)
            }
        }
    }
}

impl Drop for Resource {
    fn drop(&mut self) {
        let _ = with_activity(|env, _| {
            let _ = call(env, |env| {
                env.call_method(
                    self.0.as_obj(),
                    jni::jni_str!("release"),
                    jni::jni_sig!("()V"),
                    &[],
                )
                .map(|_| ())
            });
            Ok(())
        });
    }
}
