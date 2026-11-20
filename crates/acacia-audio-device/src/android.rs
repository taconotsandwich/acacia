//! Shared Android activity access and JNI exception translation for audio.

use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering};

use jni::objects::{JClass, JObject, JString};
use jni::{Env, JavaVM};

/// The process's JavaVM and a JNI reference to the activity, handed over
/// from `android_main`. `ndk-context` is no use here: `android-activity`
/// registers the `Application` there, and a permission request needs
/// the activity.
static VM: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static ACTIVITY: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

/// Hand the audio input the activity whose microphone permission it
/// manages: `AndroidApp::vm_as_ptr` and `AndroidApp::activity_as_ptr`.
/// The runtime calls this from `android_main` before the app runs.
///
/// # Safety
///
/// `vm` is the process's `JavaVM` and `activity` a JNI reference to the
/// activity that stays valid until the next call or the end of
/// `android_main`. Both null unsets them.
pub unsafe fn set_android_activity(vm: *mut c_void, activity: *mut c_void) {
    VM.store(vm, Ordering::Release);
    ACTIVITY.store(activity, Ordering::Release);
}

/// Run `call` on this thread, attached to the VM, with the activity the
/// runtime registered.
pub(crate) fn with_activity<T>(
    call: impl FnOnce(&mut Env<'_>, &JObject<'_>) -> jni::errors::Result<T>,
) -> Result<T, String> {
    let raw_vm = VM.load(Ordering::Acquire);
    let raw_activity = ACTIVITY.load(Ordering::Acquire);
    if raw_vm.is_null() || raw_activity.is_null() {
        return Err("Android audio: no activity".to_string());
    }
    // SAFETY: `set_android_activity` promised the process's JavaVM.
    let vm = unsafe { JavaVM::from_raw(raw_vm.cast()) };
    vm.attach_current_thread(|env: &mut Env<'_>| {
        // SAFETY: `set_android_activity` promised a reference that stays
        // valid for the run; the wrapper only borrows it for this call
        // and never deletes it.
        let activity = unsafe { JObject::from_raw(env, raw_activity.cast()) };
        call(env, &activity)
    })
    .map_err(|error: jni::errors::Error| format!("Android audio: {error}"))
}

pub(crate) fn call<'local, T>(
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

/// Attached native workers must use the application's class loader because
/// JNI FindClass on those threads only searches the boot class path.
pub(crate) fn load_class<'local>(
    env: &mut Env<'local>,
    activity: &JObject<'_>,
    name: &str,
) -> jni::errors::Result<JClass<'local>> {
    let loader = env
        .call_method(
            activity,
            jni::jni_str!("getClassLoader"),
            jni::jni_sig!("()Ljava/lang/ClassLoader;"),
            &[],
        )?
        .l()?;
    let name = env.new_string(name)?;
    let class = env
        .call_method(
            loader,
            jni::jni_str!("loadClass"),
            jni::jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
            &[(&name).into()],
        )?
        .l()?;
    JClass::cast_local(env, class)
}
