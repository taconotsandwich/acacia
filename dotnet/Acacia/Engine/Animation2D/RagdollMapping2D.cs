#nullable enable
using System.Text;
using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation2D;

/// <summary>
/// Authored links from named 2D skeleton bones to 2D rigid bodies for animated
/// kinematic tracking, dynamic ragdoll simulation, and smooth recovery.
/// </summary>
public sealed partial class RagdollMapping2D : Component2D
{
    private const int InitialBoneNameCapacity = 128;

    internal RagdollMapping2D(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    /// <summary>Return the entity's native RagdollMapping2D wrapper, throwing if absent.</summary>
    public static RagdollMapping2D Of(Entity entity) =>
        ComponentRegistry.TryGet<RagdollMapping2D>(entity, out var mapping)
            ? mapping!
            : throw new InvalidOperationException("Entity does not have a RagdollMapping2D component.");

    /// <summary>
    /// Authored driving mode (<see cref="RagdollMode2D.Animated"/> or <see cref="RagdollMode2D.Ragdoll"/>).
    /// </summary>
    public unsafe RagdollMode2D Mode
    {
        get
        {
            byte raw = 0;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_ragdoll_mapping2d_get_mode(Entity, (IntPtr)(&raw)),
                "RagdollMapping2D mode read failed"
            );
            var mode = (RagdollMode2D)raw;
            EnumGuards.ThrowIfUndefined(mode, nameof(Mode));
            return mode;
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_ragdoll_mapping2d_set_mode(Entity, (byte)value),
                "RagdollMapping2D mode write failed"
            );
        }
    }

    /// <summary>Default transition duration in seconds when switching back to animated poses.</summary>
    public unsafe float BlendDuration
    {
        get
        {
            float seconds = 0f;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_ragdoll_mapping2d_get_blend_duration(Entity, (IntPtr)(&seconds)),
                "RagdollMapping2D blend duration read failed"
            );
            return seconds;
        }
        set
        {
            AnimationGuards.RequireFinite(value, nameof(value));
            AnimationGuards.RequireNonNegative(value, nameof(value));
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_ragdoll_mapping2d_set_blend_duration(Entity, value),
                "RagdollMapping2D blend duration write failed"
            );
        }
    }

    /// <summary>Optional bone name used to anchor the controller transform when recovering from ragdoll.</summary>
    public string RecoveryRootBone
    {
        get =>
            Animation2DInterop.ReadUtf8(
                (ptr, cap, len) => NativeMethods.acacia_ragdoll_mapping2d_get_recovery_root_bone(Entity, ptr, cap, len),
                "RagdollMapping2D recovery root bone read failed"
            );
        set =>
            Animation2DInterop.WriteUtf8(
                value,
                (ptr, len) => NativeMethods.acacia_ragdoll_mapping2d_set_recovery_root_bone(Entity, ptr, len),
                "RagdollMapping2D recovery root bone write failed"
            );
    }

    /// <summary>Current runtime ragdoll transition phase.</summary>
    public unsafe RagdollPhase Phase
    {
        get
        {
            byte raw = 0;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_ragdoll_mapping2d_get_phase(Entity, (IntPtr)(&raw)),
                "RagdollMapping2D phase read failed"
            );
            var phase = (RagdollPhase)raw;
            EnumGuards.ThrowIfUndefined(phase, nameof(Phase));
            return phase;
        }
    }

    /// <summary>Current blend weight in [0, 1] (`0` fully animated, `1` fully simulated).</summary>
    public unsafe float BlendWeight
    {
        get
        {
            float weight = 0f;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_ragdoll_mapping2d_get_blend_weight(Entity, (IntPtr)(&weight)),
                "RagdollMapping2D blend weight read failed"
            );
            return weight;
        }
    }

    /// <summary>Authored bone-to-rigidbody rows for this mapping.</summary>
    public unsafe IReadOnlyList<RagdollBoneEntry2D> Bones
    {
        get
        {
            uint count = 0;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_ragdoll_mapping2d_bone_count(Entity, (IntPtr)(&count)),
                "RagdollMapping2D bone count read failed"
            );
            if (count == 0)
                return Array.Empty<RagdollBoneEntry2D>();

            var entries = new RagdollBoneEntry2D[count];
            byte* stackBuf = stackalloc byte[InitialBoneNameCapacity];
            for (uint i = 0; i < count; i++)
            {
                uint nameLen = 0;
                byte hasBody = 0;
                Entity body = default;
                float weight = 0f;
                StatusCode status = NativeMethods.acacia_ragdoll_mapping2d_get_bone(
                    Entity,
                    i,
                    (IntPtr)stackBuf,
                    InitialBoneNameCapacity,
                    (IntPtr)(&nameLen),
                    (IntPtr)(&hasBody),
                    (IntPtr)(&body),
                    (IntPtr)(&weight)
                );
                string boneName;
                if (status == StatusCode.Ok)
                {
                    boneName = nameLen == 0 ? string.Empty : Encoding.UTF8.GetString(stackBuf, (int)nameLen);
                }
                else if (status == StatusCode.InvalidArgument && nameLen > InitialBoneNameCapacity)
                {
                    byte[] heap = new byte[nameLen];
                    fixed (byte* ptr = heap)
                    {
                        uint secondLen = 0;
                        Animation2DInterop.ThrowIfFailed(
                            NativeMethods.acacia_ragdoll_mapping2d_get_bone(
                                Entity,
                                i,
                                (IntPtr)ptr,
                                heap.Length,
                                (IntPtr)(&secondLen),
                                (IntPtr)(&hasBody),
                                (IntPtr)(&body),
                                (IntPtr)(&weight)
                            ),
                            "RagdollMapping2D bone read failed"
                        );
                        boneName = secondLen == 0 ? string.Empty : Encoding.UTF8.GetString(ptr, (int)secondLen);
                    }
                }
                else
                {
                    Animation2DInterop.ThrowIfFailed(status, "RagdollMapping2D bone read failed");
                    boneName = string.Empty;
                }

                Entity? resolvedBody = Animation2DInterop.ReadBoolByte(hasBody, nameof(RagdollBoneEntry2D.BodyEntity))
                    ? body
                    : null;
                entries[i] = new RagdollBoneEntry2D(boneName, resolvedBody, weight);
            }
            return entries;
        }
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_ragdoll_mapping2d_clear_bones(Entity),
                "RagdollMapping2D clear bones failed"
            );
            foreach (RagdollBoneEntry2D entry in value)
            {
                string name = entry.BoneName ?? string.Empty;
                byte hasBody = entry.BodyEntity.HasValue ? (byte)1 : (byte)0;
                Entity body = entry.BodyEntity ?? default;
                if (name.Length == 0)
                {
                    Animation2DInterop.ThrowIfFailed(
                        NativeMethods.acacia_ragdoll_mapping2d_push_bone(
                            Entity,
                            IntPtr.Zero,
                            0,
                            hasBody,
                            body,
                            entry.PhysicsWeight
                        ),
                        "RagdollMapping2D push bone failed"
                    );
                }
                else
                {
                    byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
                    fixed (byte* ptr = bytes)
                    {
                        Animation2DInterop.ThrowIfFailed(
                            NativeMethods.acacia_ragdoll_mapping2d_push_bone(
                                Entity,
                                (IntPtr)ptr,
                                bytes.Length,
                                hasBody,
                                body,
                                entry.PhysicsWeight
                            ),
                            "RagdollMapping2D push bone failed"
                        );
                    }
                }
            }
        }
    }
}
