//! Android's font scale, which the activity's configuration holds, and
//! whether animators run, which the reader's "Remove animations" setting
//! and an animator duration scale of 0 both turn off.

use std::ffi::c_void;

use acacia_window::SystemPreferences;
use jni::objects::JObject;
use jni::{Env, JavaVM};
use winit::platform::android::activity::AndroidApp;

/// The reader's settings; a field is `None` when its call fails.
pub(super) fn read(app: &AndroidApp) -> SystemPreferences {
    let activity = app.activity_as_ptr();
    // SAFETY: `AndroidApp` hands out the process's JavaVM.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    let read = vm.attach_current_thread(|env: &mut Env<'_>| -> jni::errors::Result<SystemPreferences> {
        let scale = font_scale(env, activity);
        let text_scale = cleared(env, scale);
        let animators = animators_enabled(env);
        let animators = cleared(env, animators);
        Ok(SystemPreferences {
            text_scale,
            reduced_motion: animators.map(|enabled| !enabled),
        })
    });
    read.unwrap_or_default()
}

/// The value of a call that answered, else `None`, leaving no exception
/// pending: the thread's next JNI call must not find one a failed call threw.
fn cleared<T>(env: &mut Env<'_>, answer: jni::errors::Result<T>) -> Option<T> {
    if answer.is_err() {
        env.exception_clear();
    }
    answer.ok()
}

/// `activity.getResources().getConfiguration().fontScale`.
fn font_scale(env: &mut Env<'_>, activity: *mut c_void) -> jni::errors::Result<f32> {
    // SAFETY: `AndroidApp` keeps the activity reference valid while the app
    // runs, and the wrapper only borrows it for this call, never deleting it.
    let activity = unsafe { JObject::from_raw(env, activity.cast()) };
    let resources = env
        .call_method(
            &activity,
            jni::jni_str!("getResources"),
            jni::jni_sig!("()Landroid/content/res/Resources;"),
            &[],
        )?
        .l()?;
    let configuration = env
        .call_method(
            &resources,
            jni::jni_str!("getConfiguration"),
            jni::jni_sig!("()Landroid/content/res/Configuration;"),
            &[],
        )?
        .l()?;
    env.get_field(&configuration, jni::jni_str!("fontScale"), jni::jni_sig!("F"))?
        .f()
}

/// `ValueAnimator.areAnimatorsEnabled()`, which Android 8 added.
fn animators_enabled(env: &mut Env<'_>) -> jni::errors::Result<bool> {
    env.call_static_method(
        jni::jni_str!("android/animation/ValueAnimator"),
        jni::jni_str!("areAnimatorsEnabled"),
        jni::jni_sig!("()Z"),
        &[],
    )?
    .z()
}
