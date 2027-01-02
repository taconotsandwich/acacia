//! The managed types this host resolves by name.
//!
//! Every entry here is an assembly-qualified string handed to the CLR at
//! runtime, so a type that moves namespace produces no compile error — only a
//! type-not-found far from the cause. Naming each one exactly once makes such a
//! move a single edit, and
//! `string_resolved_managed_types_resolve_through_the_production_host` resolves
//! all of them through the real hosting path so a stale name fails a test
//! rather than a launch.

/// `NativeEntry`, whose `GetVersion` carries the managed ABI handshake.
pub const NATIVE_ENTRY: &str = "Acacia.Engine.NativeEntry, Acacia.Engine";
/// `ScriptBridge`, the packet dispatch entry point into managed script code.
pub const SCRIPT_BRIDGE: &str = "Acacia.Engine.CompilerServices.ScriptBridge, Acacia.Engine";
/// `DataBridge`, which loads data assets on the managed side.
pub const DATA_BRIDGE: &str = "Acacia.Engine.CompilerServices.DataBridge, Acacia.Engine";
/// `ReloadBridge`, the gameplay assembly load and unload surface.
pub const RELOAD_BRIDGE: &str = "Acacia.Engine.ReloadBridge, Acacia.Engine";
/// `PlayModeRuntime`, the editor's enter and exit play-mode surface.
pub const PLAY_MODE_RUNTIME: &str = "Acacia.Engine.CompilerServices.PlayModeRuntime, Acacia.Engine";
/// `GeneratedRuntimeBootstrap`, emitted into the game assembly rather than the
/// engine, so callers qualify it with the target assembly stem themselves.
pub const GENERATED_RUNTIME_BOOTSTRAP: &str = "Acacia.Engine.GeneratedRuntimeBootstrap";
