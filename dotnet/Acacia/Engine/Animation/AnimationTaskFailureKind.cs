#nullable enable

namespace Acacia.Engine.Animation;

/// <summary>Why an animation task failed.</summary>
public enum AnimationTaskFailureKind
{
    /// <summary>The target is not bound, or its entity is gone.</summary>
    InvalidTarget,

    /// <summary>The target has no animator of the kind the task drives.</summary>
    MissingAnimator,

    /// <summary>The asset is missing, failed to load, or cannot be played.</summary>
    MissingAsset,

    /// <summary>The key holds nothing to act on.</summary>
    NoPlayback,

    /// <summary>The key holds a playback this task cannot act on.</summary>
    IncompatiblePlayback,

    /// <summary>A running task holds the key's playback.</summary>
    PlaybackHeldByTask,

    /// <summary>The playback ended in a way the task does not accept.</summary>
    PlaybackEnded,

    /// <summary>The target's graph declares no parameter of that name.</summary>
    UnknownParameter,

    /// <summary>The target's graph declares that parameter with another type.</summary>
    IncompatibleParameter,

    /// <summary>The blackboard has no value of the bound type under the bound key.</summary>
    MissingBlackboardValue,

    /// <summary>The animator refused a configured value.</summary>
    InvalidConfiguration,
}
