using System.ComponentModel;
using Acacia.Engine.Timeline;

namespace Acacia.Engine.CompilerServices;

/// <summary>Evaluation context supplied to binders that need access to runtime bindings.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public readonly record struct TimelineEvaluationContext(
    TimelinePlayer Player,
    TimelineDefinition Asset,
    TimelineBindingSet Bindings,
    TimelineTrack Track,
    float TimelineTime
);
