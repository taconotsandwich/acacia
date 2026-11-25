use jni::Env;
use jni::objects::{Global, JObject};

use super::super::permission::android::with_activity;

pub(super) use crate::android::call;

/// AudioRecord and AudioEffect both require release(), independently of the
/// lifetime of their JNI reference. This guard also handles partial opens.
pub(super) struct Resource(pub Global<JObject<'static>>);

impl Resource {
    test_access! {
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
