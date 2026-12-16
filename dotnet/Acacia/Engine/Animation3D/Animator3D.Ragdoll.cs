#nullable enable
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D

namespace Acacia.Engine.Animation3D;

public sealed partial class Animator3D
{
    /// <summary>
    /// Bind independently authored bodies. Requires Fixed update mode and a loaded skeleton.
    /// Recovery retains the selected bone's position and the controller's facing/scale.
    /// Game code chooses the get-up graph and facing; this does not create colliders or joints.
    /// Finish recovery before replacing bindings.
    /// </summary>
    public void ConfigureRagdoll(int recoveryRootBone, ReadOnlySpan<RagdollBoneBinding> bones)
    {
        if (recoveryRootBone < 0 || recoveryRootBone > ushort.MaxValue)
            throw new ArgumentOutOfRangeException(nameof(recoveryRootBone));
        if (bones.IsEmpty || bones.Length > ushort.MaxValue)
            throw new ArgumentOutOfRangeException(nameof(bones));
        var native = new FfiRagdollBoneBinding[bones.Length];
        for (int i = 0; i < bones.Length; i++)
        {
            var binding = bones[i];
            ArgumentNullException.ThrowIfNull(binding.Body);
            if (binding.BoneIndex < 0 || binding.BoneIndex > ushort.MaxValue)
                throw new ArgumentOutOfRangeException(nameof(bones), $"Binding {i} has an invalid bone index.");
            AnimationGraph.RequireFinite(binding.BodyOffsetPosition, nameof(bones));
            RuntimeReferenceGuards.RequireFinite(binding.BodyOffsetRotation, nameof(bones));
            if (MathF.Abs(binding.BodyOffsetRotation.LengthSquared() - 1f) > 1e-3f)
                throw new ArgumentException($"Binding {i} needs a unit attachment rotation.", nameof(bones));
            if (!float.IsFinite(binding.PhysicsWeight) || binding.PhysicsWeight < 0f || binding.PhysicsWeight > 1f)
                throw new ArgumentOutOfRangeException(nameof(bones), $"Binding {i} needs a weight in [0, 1].");
            native[i] = new FfiRagdollBoneBinding
            {
                BoneIndex = (uint)binding.BoneIndex,
                Body = binding.Body.Entity.Inner,
                OffsetPosition = new Vec3
                {
                    X = binding.BodyOffsetPosition.X,
                    Y = binding.BodyOffsetPosition.Y,
                    Z = binding.BodyOffsetPosition.Z,
                },
                OffsetRotation = new Quat
                {
                    X = binding.BodyOffsetRotation.X,
                    Y = binding.BodyOffsetRotation.Y,
                    Z = binding.BodyOffsetRotation.Z,
                    W = binding.BodyOffsetRotation.W,
                },
                PhysicsWeight = binding.PhysicsWeight,
            };
        }
        unsafe
        {
            fixed (FfiRagdollBoneBinding* pointer = native)
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_configure_ragdoll(
                        Entity.Inner,
                        (uint)recoveryRootBone,
                        (nint)pointer,
                        native.Length
                    ),
                    "Ragdoll configuration failed"
                );
        }
    }

    /// <summary>Hand bodies the animated pose and velocity, then blend on fixed ticks.</summary>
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
                    Entity.Inner,
                    (nint)(&phase),
                    (nint)(&weight),
                    (nint)(&ownsRootMotion)
                ),
                "Ragdoll state read failed"
            );
            var value = (RagdollPhase)phase;
            EnumGuards.ThrowIfUndefined(value, nameof(RagdollPhase));
            AnimationGraph.RequireFinite(weight, nameof(RagdollState.Weight));
            return new RagdollState(value, weight, ReadBoolByte(ownsRootMotion, nameof(RagdollState.OwnsRootMotion)));
        }
    }

    private void TransitionRagdoll(bool simulate, float blendSeconds)
    {
        AnimationGraph.RequireFinite(blendSeconds, nameof(blendSeconds));
        if (blendSeconds < 0f)
            throw new ArgumentOutOfRangeException(nameof(blendSeconds));
        ThrowIfFailed(
            NativeMethods.acacia_animator3d_ragdoll_transition(
                Entity.Inner,
                simulate ? (byte)1 : (byte)0,
                blendSeconds
            ),
            "Ragdoll transition failed"
        );
    }
}
#endif
