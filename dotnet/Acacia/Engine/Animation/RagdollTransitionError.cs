namespace Acacia.Engine.Animation;

/// <summary>Why an animator did not enter or leave its ragdoll.</summary>
public enum RagdollTransitionError : byte
{
    /// <summary>The node is dead or carries no animator.</summary>
    MissingAnimator = 0,

    /// <summary>The animator does not run on the fixed clock.</summary>
    UpdateMode = 1,

    /// <summary>The node has no ragdoll mapping.</summary>
    MissingMapping = 2,

    /// <summary>The blend's seconds are negative or not finite.</summary>
    Duration = 3,
}
