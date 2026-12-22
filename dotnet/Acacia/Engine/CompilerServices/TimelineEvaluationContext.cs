using System.ComponentModel;
using Acacia.Engine.Timeline;

namespace Acacia.Engine.CompilerServices;

/// <summary>Evaluation context supplied to binders that need access to runtime bindings.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public readonly record struct TimelineEvaluationContext
{
    internal TimelineEvaluationContext(
        TimelinePlayer player,
        TimelineDefinition asset,
        TimelineBindingSet bindings,
        TimelineTrack track,
        float timelineTime
    )
    {
        Player = player;
        Asset = asset;
        Bindings = bindings;
        Track = track;
        TimelineTime = timelineTime;
    }

    /// <summary>The player evaluating the track.</summary>
    public TimelinePlayer Player { get; }

    /// <summary>The runtime values assigned to the timeline's binding slots.</summary>
    public TimelineBindingSet Bindings { get; }

    /// <summary>The playback head, in timeline seconds.</summary>
    public float TimelineTime { get; }

    internal TimelineDefinition Asset { get; }

    internal TimelineTrack Track { get; }
}
