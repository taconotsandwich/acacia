//! The fourteen opt-in lifecycle callback traits.
//!
//! Each trait mirrors exactly one C# `ILifecycle` interface and has a single
//! required method whose name is the snake_case of the trait. A script opts
//! into a callback by implementing its trait; there is no fat trait, no default
//! method, and no other required item. Implementing zero of them is legal.
//!
//! | Rust trait                     | method                         | C# interface                   |
//! |--------------------------------|--------------------------------|--------------------------------|
//! | [`Awake`]                      | `awake`                        | `IAwake`                       |
//! | [`OnEnable`]                   | `on_enable`                    | `IOnEnable`                    |
//! | [`Start`]                      | `start`                        | `IStart`                       |
//! | [`Update`]                     | `update`                       | `IUpdate`                      |
//! | [`FixedUpdate`]                | `fixed_update`                 | `IFixedUpdate`                 |
//! | [`LateUpdate`]                 | `late_update`                  | `ILateUpdate`                  |
//! | [`OnDisable`]                  | `on_disable`                   | `IOnDisable`                   |
//! | [`OnDestroy`]                  | `on_destroy`                   | `IOnDestroy`                   |
//! | [`OnApplicationQuit`]          | `on_application_quit`          | `IOnApplicationQuit`           |
//! | [`OnApplicationFocusGained`]   | `on_application_focus_gained`  | `IOnApplicationFocusGained`    |
//! | [`OnApplicationFocusLost`]     | `on_application_focus_lost`    | `IOnApplicationFocusLost`      |
//! | [`OnApplicationSuspended`]     | `on_application_suspended`     | `IOnApplicationSuspended`      |
//! | [`OnApplicationResumed`]       | `on_application_resumed`       | `IOnApplicationResumed`        |
//! | [`OnLowMemory`]                | `on_low_memory`                | `IOnLowMemory`                 |

use crate::ctx::ScriptCtx;

/// Called once when the script is first created, before any `start` or `update`
/// call. Mirrors C# `IAwake`.
pub trait Awake {
    /// Run the one-time awake step.
    fn awake(&mut self, cx: &mut ScriptCtx);
}

/// Called each time the script becomes enabled. Mirrors C# `IOnEnable`.
pub trait OnEnable {
    /// Run the enable step.
    fn on_enable(&mut self, cx: &mut ScriptCtx);
}

/// Called once before the first `update`, after `awake` and `on_enable` have
/// completed. Mirrors C# `IStart`.
pub trait Start {
    /// Run the one-time start step.
    fn start(&mut self, cx: &mut ScriptCtx);
}

/// Called every frame while the script is enabled. Mirrors C# `IUpdate`.
pub trait Update {
    /// Run the per-frame update step.
    fn update(&mut self, cx: &mut ScriptCtx);
}

/// Called at a fixed timestep, independent of frame rate (physics). Mirrors C#
/// `IFixedUpdate`.
pub trait FixedUpdate {
    /// Run the fixed-timestep step.
    fn fixed_update(&mut self, cx: &mut ScriptCtx);
}

/// Called every frame after all `update` callbacks have finished. Mirrors C#
/// `ILateUpdate`.
pub trait LateUpdate {
    /// Run the per-frame late-update step.
    fn late_update(&mut self, cx: &mut ScriptCtx);
}

/// Called each time the script becomes disabled. Mirrors C# `IOnDisable`.
pub trait OnDisable {
    /// Run the disable step.
    fn on_disable(&mut self, cx: &mut ScriptCtx);
}

/// Called when the script or its node is destroyed. Mirrors C# `IOnDestroy`.
pub trait OnDestroy {
    /// Run the teardown step.
    fn on_destroy(&mut self, cx: &mut ScriptCtx);
}

/// Called once, on every live script, after the application has been asked to
/// exit and before anything is torn down. Mirrors C# `IOnApplicationQuit`.
pub trait OnApplicationQuit {
    /// Run the application-quit step.
    fn on_application_quit(&mut self, cx: &mut ScriptCtx);
}

/// Called when the application gains input focus: it held no focused window and
/// now holds at least one. Moving focus between two windows of the same
/// application is not a gain. Mirrors C# `IOnApplicationFocusGained`.
pub trait OnApplicationFocusGained {
    /// Run the focus-gained step.
    fn on_application_focus_gained(&mut self, cx: &mut ScriptCtx);
}

/// Called when the application loses input focus: its last focused window
/// stopped being focused. Mirrors C# `IOnApplicationFocusLost`.
pub trait OnApplicationFocusLost {
    /// Run the focus-lost step.
    fn on_application_focus_lost(&mut self, cx: &mut ScriptCtx);
}

/// Called when the platform suspends the application: Android stops its
/// activity, iOS moves it out of the foreground, a browser puts the page in
/// its back/forward cache. A desktop application is never suspended. The
/// platform may end a suspended application without another callback, so
/// this is the place to save. Mirrors C# `IOnApplicationSuspended`.
pub trait OnApplicationSuspended {
    /// Run the suspended step.
    fn on_application_suspended(&mut self, cx: &mut ScriptCtx);
}

/// Called when the platform resumes the suspended application. Mirrors C#
/// `IOnApplicationResumed`.
pub trait OnApplicationResumed {
    /// Run the resumed step.
    fn on_application_resumed(&mut self, cx: &mut ScriptCtx);
}

/// Called when the platform warns that memory is low, so the script can let
/// go of what it can rebuild. Only iOS and Android send the warning.
/// Mirrors C# `IOnLowMemory`.
pub trait OnLowMemory {
    /// Run the low-memory step.
    fn on_low_memory(&mut self, cx: &mut ScriptCtx);
}

#[cfg(test)]
#[path = "tests/callbacks/mod.rs"]
mod tests;
