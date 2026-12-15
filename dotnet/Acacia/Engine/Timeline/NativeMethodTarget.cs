namespace Acacia.Engine.Timeline;

/// <summary>A script type name resolved against the Rust script method tables.</summary>
internal readonly record struct NativeMethodTarget(ScriptMethodMatch Match, ulong ScriptType, bool HasMethod);
