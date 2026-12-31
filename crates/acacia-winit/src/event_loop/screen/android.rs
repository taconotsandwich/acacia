//! The activity's screen: the insets and cutout of its window and the
//! rotation of its display, read through JNI, and the orientation request the
//! activity holds. Every call runs on the thread that asks, attached to the
//! activity's JavaVM, inside one local frame that drops its references.

use std::ffi::c_void;

use acacia_window::ScreenOrientations;
use jni::objects::{JObject, JValue};
use jni::{Env, JavaVM};
use winit::platform::android::activity::AndroidApp;
use winit::window::Window;

use super::{
    ScreenBackend, ScreenReport, android_cutout, android_orientation, android_requested_orientation, android_safe_area,
    larger_edges,
};

/// Android 9, which added the display cutout.
const SDK_DISPLAY_CUTOUT: i32 = 28;
/// Android 11, which added `WindowInsets.getInsets`.
const SDK_TYPED_INSETS: i32 = 30;

pub(in crate::event_loop) struct ActivityScreen {
    app: AndroidApp,
}

impl ActivityScreen {
    pub(in crate::event_loop) fn new(app: AndroidApp) -> Self {
        Self { app }
    }

    /// Run `call` with the activity on this thread. `None` when it fails,
    /// leaving no exception pending: the thread's next JNI call must not
    /// find one a failed call threw.
    fn with_activity<T>(&self, call: impl FnOnce(&mut Env<'_>, &JObject<'_>) -> jni::errors::Result<T>) -> Option<T> {
        let activity = self.app.activity_as_ptr();
        // SAFETY: `AndroidApp` hands out the process's JavaVM.
        let vm = unsafe { JavaVM::from_raw(self.app.vm_as_ptr().cast()) };
        vm.attach_current_thread(|env: &mut Env<'_>| -> jni::errors::Result<T> {
            let answer = borrow_activity(env, activity, call);
            if answer.is_err() {
                env.exception_clear();
            }
            answer
        })
        .ok()
    }
}

fn borrow_activity<T>(
    env: &mut Env<'_>,
    activity: *mut c_void,
    call: impl FnOnce(&mut Env<'_>, &JObject<'_>) -> jni::errors::Result<T>,
) -> jni::errors::Result<T> {
    // SAFETY: `AndroidApp` keeps the activity reference valid while the app
    // runs, and the wrapper only borrows it for this call, never deleting it.
    let activity = unsafe { JObject::from_raw(env, activity.cast()) };
    call(env, &activity)
}

impl ScreenBackend for ActivityScreen {
    fn report(&mut self, _window: Option<&Window>) -> Option<ScreenReport> {
        let sdk = AndroidApp::sdk_version();
        self.with_activity(|env, activity| read_screen(env, activity, sdk))
            .flatten()
    }

    fn hold(&mut self, _window: Option<&Window>, allowed: ScreenOrientations) -> Option<ScreenOrientations> {
        let (value, applied) = android_requested_orientation(allowed);
        self.with_activity(|env, activity| {
            env.call_method(
                activity,
                jni::jni_str!("setRequestedOrientation"),
                jni::jni_sig!("(I)V"),
                &[JValue::Int(value)],
            )?
            .v()
        })
        .map(|()| applied)
    }
}

/// The screen under the activity's window; `None` while the window has no
/// decor view attached to a display, which is when it has no insets.
fn read_screen(env: &mut Env<'_>, activity: &JObject<'_>, sdk: i32) -> jni::errors::Result<Option<ScreenReport>> {
    let window = env
        .call_method(
            activity,
            jni::jni_str!("getWindow"),
            jni::jni_sig!("()Landroid/view/Window;"),
            &[],
        )?
        .l()?;
    if window.as_raw().is_null() {
        return Ok(None);
    }
    let decor = env
        .call_method(
            &window,
            jni::jni_str!("getDecorView"),
            jni::jni_sig!("()Landroid/view/View;"),
            &[],
        )?
        .l()?;
    let insets = env
        .call_method(
            &decor,
            jni::jni_str!("getRootWindowInsets"),
            jni::jni_sig!("()Landroid/view/WindowInsets;"),
            &[],
        )?
        .l()?;
    let display = env
        .call_method(
            &decor,
            jni::jni_str!("getDisplay"),
            jni::jni_sig!("()Landroid/view/Display;"),
            &[],
        )?
        .l()?;
    if insets.as_raw().is_null() || display.as_raw().is_null() {
        return Ok(None);
    }
    let width = env
        .call_method(&decor, jni::jni_str!("getWidth"), jni::jni_sig!("()I"), &[])?
        .i()?;
    let height = env
        .call_method(&decor, jni::jni_str!("getHeight"), jni::jni_sig!("()I"), &[])?
        .i()?;
    let rotation = env
        .call_method(&display, jni::jni_str!("getRotation"), jni::jni_sig!("()I"), &[])?
        .i()?;

    let cutout = if sdk >= SDK_DISPLAY_CUTOUT {
        let cutout = env
            .call_method(
                &insets,
                jni::jni_str!("getDisplayCutout"),
                jni::jni_sig!("()Landroid/view/DisplayCutout;"),
                &[],
            )?
            .l()?;
        (!cutout.as_raw().is_null()).then_some(cutout)
    } else {
        None
    };
    let edges = if sdk >= SDK_TYPED_INSETS {
        typed_insets(env, &insets)?
    } else {
        let bars = system_window_insets(env, &insets)?;
        match &cutout {
            Some(cutout) => larger_edges(bars, cutout_safe_insets(env, cutout)?),
            None => bars,
        }
    };
    let cutouts = match &cutout {
        Some(cutout) => cutout_rects(env, cutout)?,
        None => Vec::new(),
    };
    Ok(Some(ScreenReport {
        safe_area: android_safe_area(edges),
        cutouts,
        orientation: android_orientation(rotation, width, height),
    }))
}

/// `insets.getInsets(Type.systemBars() | Type.displayCutout())`.
fn typed_insets(env: &mut Env<'_>, insets: &JObject<'_>) -> jni::errors::Result<[i32; 4]> {
    let types = jni::jni_str!("android/view/WindowInsets$Type");
    let bars = env
        .call_static_method(types, jni::jni_str!("systemBars"), jni::jni_sig!("()I"), &[])?
        .i()?;
    let cutout = env
        .call_static_method(types, jni::jni_str!("displayCutout"), jni::jni_sig!("()I"), &[])?
        .i()?;
    let held = env
        .call_method(
            insets,
            jni::jni_str!("getInsets"),
            jni::jni_sig!("(I)Landroid/graphics/Insets;"),
            &[JValue::Int(bars | cutout)],
        )?
        .l()?;
    int_edges(env, &held)
}

/// `insets.getSystemWindowInset{Left,Top,Right,Bottom}()`.
fn system_window_insets(env: &mut Env<'_>, insets: &JObject<'_>) -> jni::errors::Result<[i32; 4]> {
    Ok([
        env.call_method(
            insets,
            jni::jni_str!("getSystemWindowInsetLeft"),
            jni::jni_sig!("()I"),
            &[],
        )?
        .i()?,
        env.call_method(
            insets,
            jni::jni_str!("getSystemWindowInsetTop"),
            jni::jni_sig!("()I"),
            &[],
        )?
        .i()?,
        env.call_method(
            insets,
            jni::jni_str!("getSystemWindowInsetRight"),
            jni::jni_sig!("()I"),
            &[],
        )?
        .i()?,
        env.call_method(
            insets,
            jni::jni_str!("getSystemWindowInsetBottom"),
            jni::jni_sig!("()I"),
            &[],
        )?
        .i()?,
    ])
}

/// `cutout.getSafeInset{Left,Top,Right,Bottom}()`.
fn cutout_safe_insets(env: &mut Env<'_>, cutout: &JObject<'_>) -> jni::errors::Result<[i32; 4]> {
    Ok([
        env.call_method(cutout, jni::jni_str!("getSafeInsetLeft"), jni::jni_sig!("()I"), &[])?
            .i()?,
        env.call_method(cutout, jni::jni_str!("getSafeInsetTop"), jni::jni_sig!("()I"), &[])?
            .i()?,
        env.call_method(cutout, jni::jni_str!("getSafeInsetRight"), jni::jni_sig!("()I"), &[])?
            .i()?,
        env.call_method(cutout, jni::jni_str!("getSafeInsetBottom"), jni::jni_sig!("()I"), &[])?
            .i()?,
    ])
}

/// `cutout.getBoundingRects()`, the empty ones left out.
fn cutout_rects(env: &mut Env<'_>, cutout: &JObject<'_>) -> jni::errors::Result<Vec<acacia_core::Rect>> {
    let list = env
        .call_method(
            cutout,
            jni::jni_str!("getBoundingRects"),
            jni::jni_sig!("()Ljava/util/List;"),
            &[],
        )?
        .l()?;
    let count = env
        .call_method(&list, jni::jni_str!("size"), jni::jni_sig!("()I"), &[])?
        .i()?;
    let mut rects = Vec::new();
    for index in 0..count {
        let rect = env
            .call_method(
                &list,
                jni::jni_str!("get"),
                jni::jni_sig!("(I)Ljava/lang/Object;"),
                &[JValue::Int(index)],
            )?
            .l()?;
        rects.extend(android_cutout(int_edges(env, &rect)?));
    }
    Ok(rects)
}

/// The `left`, `top`, `right` and `bottom` fields `android.graphics.Insets`
/// and `android.graphics.Rect` both have.
fn int_edges(env: &mut Env<'_>, edges: &JObject<'_>) -> jni::errors::Result<[i32; 4]> {
    Ok([
        env.get_field(edges, jni::jni_str!("left"), jni::jni_sig!("I"))?.i()?,
        env.get_field(edges, jni::jni_str!("top"), jni::jni_sig!("I"))?.i()?,
        env.get_field(edges, jni::jni_str!("right"), jni::jni_sig!("I"))?.i()?,
        env.get_field(edges, jni::jni_str!("bottom"), jni::jni_sig!("I"))?.i()?,
    ])
}
