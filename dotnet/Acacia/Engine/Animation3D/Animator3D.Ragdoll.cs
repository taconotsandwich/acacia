#nullable enable
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D

using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

public sealed partial class Animator3D
{
    /// <summary>
    /// Hand the bodies of the node's authored RagdollMapping3D the animated pose and
    /// velocity, then blend on fixed ticks. Requires Fixed update mode; a node
    /// without a mapping refuses.
    /// </summary>
    public void EnterRagdoll(float blendSeconds) => TransitionRagdoll(true, blendSeconds);

    /// <summary>Blend back to the running graph without returning to the old root position.</summary>
    public void RecoverFromRagdoll(float blendSeconds) => TransitionRagdoll(false, blendSeconds);

    public RagdollState GetRagdollState()
    {
        unsafe
        {
            byte phase,
                ownsRootMotion;
            float weight;
            ThrowIfFailed(
                NativeMethods.acacia_animator3d_ragdoll_state(
                    Entity,
                    (nint)(&phase),
                    (nint)(&weight),
                    (nint)(&ownsRootMotion)
                ),
                "Ragdoll state read failed"
            );
            var value = (RagdollPhase)phase;
            EnumGuards.ThrowIfUndefined(value, nameof(RagdollPhase));
            AnimationGuards.RequireFinite(weight, nameof(RagdollState.Weight));
            return new RagdollState(value, weight, ReadBoolByte(ownsRootMotion, nameof(RagdollState.OwnsRootMotion)));
        }
    }

    private void TransitionRagdoll(bool simulate, float blendSeconds)
    {
        AnimationGuards.RequireFinite(blendSeconds, nameof(blendSeconds));
        if (blendSeconds < 0f)
            throw new ArgumentOutOfRangeException(nameof(blendSeconds));
        RagdollTransitionException.ThrowIfFailed(
            NativeMethods.acacia_animator3d_ragdoll_transition(Entity, simulate ? (byte)1 : (byte)0, blendSeconds),
            "Ragdoll transition failed"
        );
    }
}
#endif
