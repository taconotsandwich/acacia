//! Microphone permission on Android.
//!
//! The app asks through `Activity.requestPermissions`, but a `NativeActivity`
//! has no Java code to receive `onRequestPermissionsResult`, so the answer is
//! read back by polling: `checkSelfPermission` says when it was granted, and
//! the system dialog taking the window focus and giving it back with the
//! permission still refused says when it was denied. A permission the system
//! will not put a dialog up for, because the user refused it for good,
//! resolves on the next request instead: the system then shows no rationale
//! although one request already went out from this process.
//!
//! [`Rules`] holds that reasoning and compiles everywhere so the host tests
//! it; the JNI calls below it are the Android-only part.

use super::AudioInputPermission;

/// What one poll of the system sees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::input) struct Observation {
    /// `checkSelfPermission` reports the permission as granted.
    pub granted: bool,
    /// The activity's window has the focus.
    pub focused: bool,
}

/// What a request has to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::input) enum RequestAction {
    /// Put the system dialog up.
    Ask,
    /// The system will not ask again; the permission is denied.
    Refuse,
    /// Granted already, or the dialog is up.
    Nothing,
}

/// The permission as the polls and requests so far leave it.
#[derive(Debug, Default)]
pub(in crate::input) struct Rules {
    state: AudioInputPermission,
    /// A request went out from this process.
    requested: bool,
    /// The dialog took the window focus since the last request.
    unfocused: bool,
}

impl Rules {
    pub(in crate::input) fn state(&self) -> AudioInputPermission {
        self.state
    }

    /// Fold in one poll and return the state it leaves.
    pub(in crate::input) fn observe(&mut self, seen: Observation) -> AudioInputPermission {
        if seen.granted {
            self.state = AudioInputPermission::Granted;
            self.unfocused = false;
            return self.state;
        }
        match self.state {
            // The system kills an app whose permission it revokes; a process
            // that sees the revocation anyway has lost the permission.
            AudioInputPermission::Granted => self.state = AudioInputPermission::Denied,
            AudioInputPermission::Pending => {
                if !seen.focused {
                    self.unfocused = true;
                } else if self.unfocused {
                    self.state = AudioInputPermission::Denied;
                    self.unfocused = false;
                }
            }
            AudioInputPermission::Undetermined | AudioInputPermission::Denied => {}
        }
        self.state
    }

    /// What a request has to do, given whether the system would show a
    /// rationale for asking again.
    pub(in crate::input) fn decide(&self, rationale: bool) -> RequestAction {
        let silent = self.requested && !rationale;
        match self.state {
            AudioInputPermission::Granted => RequestAction::Nothing,
            // A dialog that took the focus is still up; one that never came
            // was the system refusing without asking.
            AudioInputPermission::Pending if silent && !self.unfocused => RequestAction::Refuse,
            AudioInputPermission::Pending => RequestAction::Nothing,
            AudioInputPermission::Undetermined | AudioInputPermission::Denied if silent => {
                RequestAction::Refuse
            }
            AudioInputPermission::Undetermined | AudioInputPermission::Denied => RequestAction::Ask,
        }
    }

    /// The dialog request went out.
    pub(in crate::input) fn asked(&mut self) {
        self.state = AudioInputPermission::Pending;
        self.requested = true;
        self.unfocused = false;
    }

    /// The system refused to ask.
    pub(in crate::input) fn refused(&mut self) {
        self.state = AudioInputPermission::Denied;
        self.unfocused = false;
    }
}

#[cfg(all(not(test), target_os = "android"))]
pub(in crate::input) use jni_calls::Permission;
#[cfg(all(not(test), target_os = "android"))]
pub use jni_calls::set_android_activity;
#[cfg(all(not(test), target_os = "android"))]
pub(in crate::input) use jni_calls::with_activity;

#[cfg(all(not(test), target_os = "android"))]
mod jni_calls {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicPtr, Ordering};

    use jni::objects::{JObject, JValue};
    use jni::{Env, JavaVM};

    use super::{Observation, RequestAction, Rules};
    use crate::AudioError;
    use crate::input::AudioInputPermission;

    const RECORD_AUDIO: &str = "android.permission.RECORD_AUDIO";
    /// `PackageManager.PERMISSION_GRANTED`.
    const PERMISSION_GRANTED: i32 = 0;
    /// Handed back through `onRequestPermissionsResult`, which nobody
    /// receives; any value the app does not use elsewhere does.
    const REQUEST_CODE: i32 = 0x4143_4155;

    /// The rules, fed from the activity through JNI.
    #[derive(Debug, Default)]
    pub(in crate::input) struct Permission {
        rules: Rules,
    }

    impl Permission {
        pub(in crate::input) fn poll(&mut self) -> Result<AudioInputPermission, String> {
            let seen = with_activity(|env, activity| {
                Ok(Observation {
                    granted: check_self_permission(env, activity)?,
                    focused: has_window_focus(env, activity)?,
                })
            })?;
            Ok(self.rules.observe(seen))
        }

        pub(in crate::input) fn request(&mut self) -> Result<(), AudioError> {
            let rationale = with_activity(should_show_rationale).map_err(AudioError::Device)?;
            match self.rules.decide(rationale) {
                RequestAction::Ask => {
                    with_activity(request_permissions).map_err(AudioError::Device)?;
                    self.rules.asked();
                    Ok(())
                }
                RequestAction::Refuse => {
                    self.rules.refused();
                    Err(AudioError::InputPermission(self.rules.state()))
                }
                RequestAction::Nothing => Ok(()),
            }
        }
    }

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
    pub(in crate::input) fn with_activity<T>(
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

    fn check_self_permission(
        env: &mut Env<'_>,
        activity: &JObject<'_>,
    ) -> jni::errors::Result<bool> {
        let name = env.new_string(RECORD_AUDIO)?;
        let status = env
            .call_method(
                activity,
                jni::jni_str!("checkSelfPermission"),
                jni::jni_sig!("(Ljava/lang/String;)I"),
                &[(&name).into()],
            )?
            .i()?;
        Ok(status == PERMISSION_GRANTED)
    }

    fn has_window_focus(env: &mut Env<'_>, activity: &JObject<'_>) -> jni::errors::Result<bool> {
        env.call_method(
            activity,
            jni::jni_str!("hasWindowFocus"),
            jni::jni_sig!("()Z"),
            &[],
        )?
        .z()
    }

    fn should_show_rationale(
        env: &mut Env<'_>,
        activity: &JObject<'_>,
    ) -> jni::errors::Result<bool> {
        let name = env.new_string(RECORD_AUDIO)?;
        env.call_method(
            activity,
            jni::jni_str!("shouldShowRequestPermissionRationale"),
            jni::jni_sig!("(Ljava/lang/String;)Z"),
            &[(&name).into()],
        )?
        .z()
    }

    fn request_permissions(env: &mut Env<'_>, activity: &JObject<'_>) -> jni::errors::Result<()> {
        let name = env.new_string(RECORD_AUDIO)?;
        let names = env.new_object_array(1, jni::jni_str!("java/lang/String"), &name)?;
        env.call_method(
            activity,
            jni::jni_str!("requestPermissions"),
            jni::jni_sig!("([Ljava/lang/String;I)V"),
            &[(&names).into(), JValue::Int(REQUEST_CODE)],
        )?
        .v()
    }
}
