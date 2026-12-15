#nullable enable

namespace Acacia.Engine.Animation;

/// <summary>
/// The animator a task drives. The default is the entity that owns the behavior graph; any other
/// value is a name bound with <see cref="AnimationTaskBlackboard.BindAnimatorTarget"/>.
/// </summary>
public readonly record struct AnimatorTarget(uint Value)
{
    /// <summary>Gets whether this means the behavior's owner.</summary>
    public bool IsOwner => Value == 0;
}

/// <summary>
/// A key for one playback on the blackboard, so one task can start it and another can wait for it,
/// queue after it or stop it. The default is no key. It is where tasks find what they started, not
/// where it shows: a pose state shows on a graph's playback channel node, whatever key holds it.
/// </summary>
public readonly record struct PlaybackKey(uint Value)
{
    /// <summary>Gets whether this is no key.</summary>
    public bool IsNone => Value == 0;
}

/// <summary>How long a task that starts a playback stays running.</summary>
public enum AnimationTaskCompletion
{
    /// <summary>Until the playback ends. A task that ends first stops and releases it.</summary>
    WhenFinished,

    /// <summary>
    /// Until the playback has started. It then outlives the task, held under the task's key until
    /// something replaces it, stops it, or waits for it to end.
    /// </summary>
    WhenStarted,
}

/// <summary>Which endings satisfy a wait.</summary>
public enum PlaybackWaitCondition
{
    /// <summary>Only completing. Any other ending fails the wait.</summary>
    Completed,

    /// <summary>Any ending.</summary>
    Ended,
}

/// <summary>What a task observing a signal does when the signal is absent.</summary>
public enum AnimationObservation
{
    /// <summary>Fail, so the check reads as a condition.</summary>
    Check,

    /// <summary>Keep running until the signal appears.</summary>
    Wait,
}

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

/// <summary>An animation task's explicit failure, retained on the blackboard.</summary>
public readonly record struct AnimationTaskFailure(AnimationTaskFailureKind Kind, string Task, string Message);
