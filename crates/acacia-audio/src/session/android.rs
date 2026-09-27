use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError, Weak};

use jni::objects::{Global, JClass, JObject, JValue};
use jni::{EnvUnowned, NativeMethod};

use super::Session;
use crate::AudioError;
use crate::android::{call, with_activity};

type Sessions = HashMap<u64, Weak<Session>>;
static SESSIONS: OnceLock<Mutex<Sessions>> = OnceLock::new();
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn sessions() -> &'static Mutex<Sessions> {
    SESSIONS.get_or_init(Mutex::default)
}

pub(super) struct Controller {
    registration: Registration,
    object: Global<JObject<'static>>,
}

struct Registration(u64);

impl Drop for Registration {
    fn drop(&mut self) {
        sessions()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.0);
    }
}

impl Controller {
    pub(super) fn new(session: Weak<Session>) -> Result<Self, String> {
        let id = NEXT_ID
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| {
                (id < i64::MAX as u64).then_some(id + 1)
            })
            .map_err(|_| "Android audio session IDs exhausted")?;
        let registration = Registration(id);
        sessions()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, session);
        let object = with_activity(|env, activity| {
            Ok(call(env, |env| {
                // Attached native workers need the application's loader; FindClass
                // on those threads only searches the boot class path.
                let loader = env
                    .call_method(
                        activity,
                        jni::jni_str!("getClassLoader"),
                        jni::jni_sig!("()Ljava/lang/ClassLoader;"),
                        &[],
                    )?
                    .l()?;
                let name = env.new_string("com.acacia.audio.AudioFocus")?;
                let class = env
                    .call_method(
                        &loader,
                        jni::jni_str!("loadClass"),
                        jni::jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
                        &[(&name).into()],
                    )?
                    .l()?;
                let class = JClass::cast_local(env, class)?;
                // SAFETY: native_state is a static JNI method with the (JI)V signature.
                unsafe {
                    env.register_native_methods(
                        &class,
                        &[NativeMethod::from_raw_parts(
                            jni::jni_str!("nativeState"),
                            jni::jni_str!("(JI)V"),
                            native_state as *mut std::ffi::c_void,
                        )],
                    )?;
                }
                let object = env
                    .call_static_method(
                        &class,
                        jni::jni_str!("acquire"),
                        jni::jni_sig!("(Landroid/content/Context;J)Lcom/acacia/audio/AudioFocus;"),
                        &[activity.into(), JValue::Long(id as i64)],
                    )?
                    .l()?;
                match env.new_global_ref(&object) {
                    Ok(global) => Ok(global),
                    Err(error) => {
                        env.exception_clear();
                        let _ = env.call_method(
                            &object,
                            jni::jni_str!("release"),
                            jni::jni_sig!("(J)V"),
                            &[JValue::Long(id as i64)],
                        );
                        env.exception_clear();
                        Err(error)
                    }
                }
            }))
        })??;
        Ok(Self {
            registration,
            object,
        })
    }

    pub(super) fn resume(&self, session: &Session) -> Result<(), AudioError> {
        let Some(revision) = session.begin_resume()? else {
            return Ok(());
        };
        let result = with_activity(|env, _| {
            Ok(call(env, |env| {
                env.call_method(
                    self.object.as_obj(),
                    jni::jni_str!("resume"),
                    jni::jni_sig!("()V"),
                    &[],
                )
                .map(|_| ())
            }))
        })
        .and_then(std::convert::identity);
        if let Err(error) = &result {
            // Java normally publishes the failure. Cover JNI failures before
            // it is entered without overwriting a newer focus callback.
            session.complete_resume(revision, Err(error.clone()));
        }
        result.map_err(AudioError::Device)
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        // Retire the callback token before abandoning focus. No queued Java
        // callback can mutate a later session that happens to reuse memory.
        sessions()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.registration.0);
        let _ = with_activity(|env, _| {
            Ok(call(env, |env| {
                env.call_method(
                    self.object.as_obj(),
                    jni::jni_str!("release"),
                    jni::jni_sig!("(J)V"),
                    &[JValue::Long(self.registration.0 as i64)],
                )
                .map(|_| ())
            }))
        });
    }
}

extern "system" fn native_state(_env: EnvUnowned<'_>, _class: JClass<'_>, id: i64, state: i32) {
    let session = sessions()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&(id as u64))
        .and_then(Weak::upgrade);
    if let Some(session) = session {
        session.android_focus_changed(state);
    }
}
