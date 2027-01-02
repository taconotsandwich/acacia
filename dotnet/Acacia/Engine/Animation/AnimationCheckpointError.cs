namespace Acacia.Engine.Animation;

/// <summary>Why a checkpoint could not be captured, polled or restored.</summary>
public enum AnimationCheckpointError : byte
{
    /// <summary>The node is dead or carries no animator.</summary>
    MissingAnimator = 0,

    /// <summary>The world has no checkpoint store.</summary>
    NoCheckpointStore = 1,

    /// <summary>The world that held the checkpoint is gone.</summary>
    WorldDropped = 2,

    /// <summary>A capture or restore is still waiting for its update boundary.</summary>
    Pending = 3,

    /// <summary>The capture at the end of the update was rejected.</summary>
    CaptureRejected = 4,

    /// <summary>The restore before the simulation update was rejected; the animator was left as it was.</summary>
    RestoreRejected = 5,
}
