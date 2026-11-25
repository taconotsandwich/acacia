use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::thread::Thread;

use jni::objects::{Global, JClass, JObject, JValue};
use jni::{EnvUnowned, JavaVM, NativeMethod};

use crate::android::{call, load_class, with_activity};

static WATCHERS: OnceLock<Mutex<HashMap<u64, Thread>>> = OnceLock::new();
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn watchers() -> &'static Mutex<HashMap<u64, Thread>> {
    WATCHERS.get_or_init(Mutex::default)
}

struct Registration(u64);

impl Registration {
    fn retire(&self) {
        watchers()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.0);
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.retire();
    }
}

pub(super) struct Notifications {
    registration: Registration,
    object: Global<JObject<'static>>,
    vm: JavaVM,
}

impl Notifications {
    test_access! {
        pub(super) fn new(thread: Thread) -> Result<Self, String> {
            let id = NEXT_ID
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| {
                    (id < i64::MAX as u64).then_some(id + 1)
                })
                .map_err(|_| "Android audio device watcher IDs exhausted")?;
            let registration = Registration(id);
            watchers()
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(id, thread);
            let (object, vm) = with_activity(|env, activity| {
                Ok(call(env, |env| {
                    let vm = env.get_java_vm()?;
                    let class = load_class(env, activity, "com.acacia.audio.AudioDevices")?;
                    // SAFETY: native_changed is the static JNI callback with (J)V signature.
                    unsafe {
                        env.register_native_methods(
                            &class,
                            &[NativeMethod::from_raw_parts(
                                jni::jni_str!("nativeChanged"),
                                jni::jni_str!("(J)V"),
                                native_changed as *mut std::ffi::c_void,
                            )],
                        )?;
                    }
                    let object = env
                        .call_static_method(
                            &class,
                            jni::jni_str!("watch"),
                            jni::jni_sig!(
                                "(Landroid/content/Context;J)Lcom/acacia/audio/AudioDevices;"
                            ),
                            &[activity.into(), JValue::Long(id as i64)],
                        )?
                        .l()?;
                    match env.new_global_ref(&object) {
                        Ok(global) => Ok((global, vm)),
                        Err(error) => {
                            env.exception_clear();
                            let _ = env.call_method(
                                object,
                                jni::jni_str!("close"),
                                jni::jni_sig!("()V"),
                                &[],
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
                vm,
            })
        }
    }
}

impl Drop for Notifications {
    fn drop(&mut self) {
        // Retire before Java unregistration; queued callbacks never identify
        // a later watcher, even if a new activity has replaced the old one.
        self.registration.retire();
        // Keep the process VM and application-scoped Java owner, so cleanup
        // does not depend on an activity pointer remaining registered.
        let result = self
            .vm
            .attach_current_thread(|env| {
                Ok::<_, jni::errors::Error>(call(env, |env| {
                    env.call_method(
                        self.object.as_obj(),
                        jni::jni_str!("close"),
                        jni::jni_sig!("()V"),
                        &[],
                    )
                    .map(|_| ())
                }))
            })
            .map_err(|error| error.to_string())
            .and_then(std::convert::identity);
        if let Err(error) = result {
            eprintln!("Android audio device notification removal failed: {error}");
        }
    }
}

extern "system" fn native_changed(_env: EnvUnowned<'_>, _class: JClass<'_>, id: i64) {
    let thread = watchers()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&(id as u64))
        .cloned();
    if let Some(thread) = thread {
        thread.unpark();
    }
}
