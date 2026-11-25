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
//! Both reads are calls through JNI, and the permission check may cross to the
//! system server, so a thread of its own makes them and a frame folds in what
//! that thread last saw.
//! [`Rules`] holds that reasoning and compiles everywhere so the host tests
//! it; the JNI calls below it are the Android-only part.

use acacia_audio_core::AudioInputPermission;
test_access! {

/// What one poll of the system sees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::input) struct Observation {
    /// `checkSelfPermission` reports the permission as granted.
    pub granted: bool,
    /// The activity's window has the focus.
    pub focused: bool,
}
}

test_access! {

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
}

test_access! {

/// The permission as the polls and requests so far leave it.
#[derive(Debug, Default)]
pub(in crate::input) struct Rules {
    state: AudioInputPermission,
    /// A request went out from this process.
    requested: bool,
    /// The dialog took the window focus since the last request.
    unfocused: bool,
}
}

impl Rules {
    test_access! {
        pub(in crate::input) fn state(&self) -> AudioInputPermission {
            self.state
        }
    }

    test_access! {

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
    }

    test_access! {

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
    }

    test_access! {

        /// The dialog request went out.
        pub(in crate::input) fn asked(&mut self) {
            self.state = AudioInputPermission::Pending;
            self.requested = true;
            self.unfocused = false;
        }
    }

    test_access! {

        /// The system refused to ask.
        pub(in crate::input) fn refused(&mut self) {
            self.state = AudioInputPermission::Denied;
            self.unfocused = false;
        }
    }
}

#[cfg(all(not(test), target_os = "android"))]
pub use crate::android::set_android_activity;
#[cfg(all(not(test), target_os = "android"))]
pub(in crate::input) use crate::android::with_activity;
#[cfg(all(not(test), target_os = "android"))]
pub(in crate::input) use jni_calls::Permission;

#[cfg(all(not(test), target_os = "android"))]
#[cfg(feature = "test-support")]
pub mod jni_calls {
    use std::sync::OnceLock;
    use std::time::Duration;

    use jni::Env;
    use jni::objects::{JObject, JValue};

    use super::super::watch::Watched;
    use super::{Observation, RequestAction, Rules};
    use crate::android::with_activity;
    use acacia_audio_core::AudioError;
    use acacia_audio_core::AudioInputPermission;

    const RECORD_AUDIO: &str = "android.permission.RECORD_AUDIO";
    /// `PackageManager.PERMISSION_GRANTED`.
    const PERMISSION_GRANTED: i32 = 0;
    /// Handed back through `onRequestPermissionsResult`, which nobody
    /// receives; any value the app does not use elsewhere does.
    const REQUEST_CODE: i32 = 0x4143_4155;
    /// How long the watcher waits between looks. A refusal shows only as the
    /// dialog holding the window focus, so a look has to fall while the dialog
    /// is up, and a once-a-second look would miss a quick tap and leave the
    /// permission pending. The dialog's own animations keep it up for longer
    /// than this, and a look costs the frame nothing.
    const REREAD: Duration = Duration::from_millis(100);

    /// The permission is the process's, so one watcher serves every engine in it.
    fn watched() -> &'static Watched<Observation> {
        static WATCHED: OnceLock<Watched<Observation>> = OnceLock::new();
        WATCHED.get_or_init(|| Watched::start(|| with_activity(observe), REREAD))
    }

    /// The rules, fed from the activity through JNI.
    #[derive(Debug, Default)]
    pub(in crate::input) struct Permission {
        rules: Rules,
    }

    impl Permission {
        pub(in crate::input) fn poll(&mut self) -> Result<AudioInputPermission, String> {
            Ok(self.rules.observe(watched().latest()?))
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

    fn observe(env: &mut Env<'_>, activity: &JObject<'_>) -> jni::errors::Result<Observation> {
        Ok(Observation {
            granted: check_self_permission(env, activity)?,
            focused: has_window_focus(env, activity)?,
        })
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

#[cfg(all(not(test), target_os = "android"))]
#[cfg(not(feature = "test-support"))]
mod jni_calls {
    use std::sync::OnceLock;
    use std::time::Duration;

    use jni::Env;
    use jni::objects::{JObject, JValue};

    use super::super::watch::Watched;
    use super::{Observation, RequestAction, Rules};
    use crate::android::with_activity;
    use acacia_audio_core::AudioError;
    use acacia_audio_core::AudioInputPermission;

    const RECORD_AUDIO: &str = "android.permission.RECORD_AUDIO";
    /// `PackageManager.PERMISSION_GRANTED`.
    const PERMISSION_GRANTED: i32 = 0;
    /// Handed back through `onRequestPermissionsResult`, which nobody
    /// receives; any value the app does not use elsewhere does.
    const REQUEST_CODE: i32 = 0x4143_4155;
    /// How long the watcher waits between looks. A refusal shows only as the
    /// dialog holding the window focus, so a look has to fall while the dialog
    /// is up, and a once-a-second look would miss a quick tap and leave the
    /// permission pending. The dialog's own animations keep it up for longer
    /// than this, and a look costs the frame nothing.
    const REREAD: Duration = Duration::from_millis(100);

    /// The permission is the process's, so one watcher serves every engine in it.
    fn watched() -> &'static Watched<Observation> {
        static WATCHED: OnceLock<Watched<Observation>> = OnceLock::new();
        WATCHED.get_or_init(|| Watched::start(|| with_activity(observe), REREAD))
    }

    /// The rules, fed from the activity through JNI.
    #[derive(Debug, Default)]
    pub(in crate::input) struct Permission {
        rules: Rules,
    }

    impl Permission {
        pub(in crate::input) fn poll(&mut self) -> Result<AudioInputPermission, String> {
            Ok(self.rules.observe(watched().latest()?))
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

    fn observe(env: &mut Env<'_>, activity: &JObject<'_>) -> jni::errors::Result<Observation> {
        Ok(Observation {
            granted: check_self_permission(env, activity)?,
            focused: has_window_focus(env, activity)?,
        })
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
