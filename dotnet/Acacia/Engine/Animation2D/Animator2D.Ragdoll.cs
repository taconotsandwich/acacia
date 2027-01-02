#nullable enable
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D

using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation2D;

public sealed partial class Animator2D
{
    /// <summary>
    /// Hand the bodies of the node's authored <see cref="RagdollMapping2D"/> the
    /// animated pose and blend to simulation over fixed ticks.
    /// </summary>
    public void EnterRagdoll(float blendSeconds) => TransitionRagdoll(true, blendSeconds);

    /// <summary>Blend back to animated poses over fixed ticks.</summary>
    public void RecoverFromRagdoll(float blendSeconds) => TransitionRagdoll(false, blendSeconds);

    /// <summary>Read the current 2D ragdoll transition phase and blend weight.</summary>
    public unsafe RagdollState GetRagdollState()
    {
        byte phase = 0;
        byte ownsRootMotion = 0;
        float weight = 0f;
        RagdollTransitionException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_ragdoll_state(
                Entity,
                (IntPtr)(&phase),
                (IntPtr)(&weight),
                (IntPtr)(&ownsRootMotion)
            ),
            "Animator2D ragdoll state read failed"
        );
        var value = (RagdollPhase)phase;
        EnumGuards.ThrowIfUndefined(value, nameof(RagdollPhase));
        AnimationGuards.RequireFinite(weight, nameof(RagdollState.Weight));
        return new RagdollState(
            value,
            weight,
            Animation2DInterop.ReadBoolByte(ownsRootMotion, nameof(RagdollState.OwnsRootMotion))
        );
    }

    private void TransitionRagdoll(bool simulate, float blendSeconds)
    {
        AnimationGuards.RequireFinite(blendSeconds, nameof(blendSeconds));
        AnimationGuards.RequireNonNegative(blendSeconds, nameof(blendSeconds));
        RagdollTransitionException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_ragdoll_transition(Entity, simulate ? (byte)1 : (byte)0, blendSeconds),
            "Animator2D ragdoll transition failed"
        );
    }
}
#endif
