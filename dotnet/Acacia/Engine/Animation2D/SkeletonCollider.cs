#nullable enable

namespace Acacia.Engine.Animation2D;

/// <summary>
/// Synchronizes a deformed 2D skeletal bounding-box attachment polygon into this
/// entity's 2D physics polygon collider.
/// </summary>
public sealed partial class SkeletonCollider : Component2D
{
    internal SkeletonCollider(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    /// <summary>Return the entity's native SkeletonCollider wrapper, throwing if absent.</summary>
    public static SkeletonCollider Of(Entity entity) =>
        ComponentRegistry.TryGet<SkeletonCollider>(entity, out var collider)
            ? collider!
            : throw new InvalidOperationException("Entity does not have a SkeletonCollider component.");

    /// <summary>
    /// Optional explicit <see cref="Animator2D"/> source entity, or null to resolve self/nearest ancestor.
    /// </summary>
    public unsafe Entity? Source
    {
        get
        {
            byte has = 0;
            Entity source = default;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton_collider_get_source(Entity, (IntPtr)(&has), (IntPtr)(&source)),
                "SkeletonCollider source read failed"
            );
            return Animation2DInterop.ReadBoolByte(has, nameof(Source)) ? source : null;
        }
        set =>
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton_collider_set_source(
                    Entity,
                    value.HasValue ? (byte)1 : (byte)0,
                    value ?? default
                ),
                "SkeletonCollider source write failed"
            );
    }

    /// <summary>Slot name carrying the bounding-box attachment to synchronize.</summary>
    public string SlotName
    {
        get =>
            Animation2DInterop.ReadUtf8(
                (ptr, cap, len) => NativeMethods.acacia_skeleton_collider_get_slot_name(Entity, ptr, cap, len),
                "SkeletonCollider slot name read failed"
            );
        set =>
            Animation2DInterop.WriteUtf8(
                value,
                (ptr, len) => NativeMethods.acacia_skeleton_collider_set_slot_name(Entity, ptr, len),
                "SkeletonCollider slot name write failed"
            );
    }

    /// <summary>Optional explicit attachment name override on <see cref="SlotName"/>.</summary>
    public string AttachmentOverride
    {
        get =>
            Animation2DInterop.ReadUtf8(
                (ptr, cap, len) =>
                    NativeMethods.acacia_skeleton_collider_get_attachment_override(Entity, ptr, cap, len),
                "SkeletonCollider attachment override read failed"
            );
        set =>
            Animation2DInterop.WriteUtf8(
                value,
                (ptr, len) => NativeMethods.acacia_skeleton_collider_set_attachment_override(Entity, ptr, len),
                "SkeletonCollider attachment override write failed"
            );
    }

    /// <summary>Whether the synchronized 2D polygon collider acts as a trigger volume.</summary>
    public unsafe bool IsTrigger
    {
        get
        {
            byte raw = 0;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton_collider_get_is_trigger(Entity, (IntPtr)(&raw)),
                "SkeletonCollider trigger flag read failed"
            );
            return Animation2DInterop.ReadBoolByte(raw, nameof(IsTrigger));
        }
        set =>
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton_collider_set_is_trigger(Entity, value ? (byte)1 : (byte)0),
                "SkeletonCollider trigger flag write failed"
            );
    }
}
