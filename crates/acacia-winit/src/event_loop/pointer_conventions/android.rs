//! Android's double-tap limits, which `ViewConfiguration` answers.

use std::ffi::c_void;

use jni::objects::{JObject, JValue};
use jni::{Env, JavaVM};
use winit::platform::android::activity::AndroidApp;

use super::{DoubleClickSetting, android_double_click};

/// The double-tap timeout and the activity's scaled double-tap slop; None
/// when a call fails.
pub(super) fn double_click(app: &AndroidApp) -> Option<DoubleClickSetting> {
    let activity = app.activity_as_ptr();
    // SAFETY: `AndroidApp` hands out the process's JavaVM.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    let read = vm.attach_current_thread(|env: &mut Env<'_>| -> jni::errors::Result<(i32, i32)> {
        let limits = read_limits(env, activity);
        if limits.is_err() {
            // A call that threw leaves its exception pending, and the
            // thread's next JNI call must not find it.
            env.exception_clear();
        }
        limits
    });
    let (timeout, slop) = read.ok()?;
    Some(android_double_click(timeout, slop))
}

/// `ViewConfiguration.getDoubleTapTimeout()` and
/// `ViewConfiguration.get(activity).getScaledDoubleTapSlop()`.
fn read_limits(env: &mut Env<'_>, activity: *mut c_void) -> jni::errors::Result<(i32, i32)> {
    let class = jni::jni_str!("android/view/ViewConfiguration");
    let timeout = env
        .call_static_method(class, jni::jni_str!("getDoubleTapTimeout"), jni::jni_sig!("()I"), &[])?
        .i()?;
    // SAFETY: `AndroidApp` keeps the activity reference valid while the app
    // runs, and the wrapper only borrows it for this call, never deleting it.
    let activity = unsafe { JObject::from_raw(env, activity.cast()) };
    let configuration = env
        .call_static_method(
            class,
            jni::jni_str!("get"),
            jni::jni_sig!("(Landroid/content/Context;)Landroid/view/ViewConfiguration;"),
            &[JValue::Object(&activity)],
        )?
        .l()?;
    let slop = env
        .call_method(
            &configuration,
            jni::jni_str!("getScaledDoubleTapSlop"),
            jni::jni_sig!("()I"),
            &[],
        )?
        .i()?;
    Ok((timeout, slop))
}
