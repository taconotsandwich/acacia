#nullable enable

namespace Acacia.Engine.Animation2D;

/// <summary>
/// Synchronizes a 2D skeletal pose into an entity-local shadow occluder polygon
/// for 2D point lights.
/// </summary>
public sealed partial class SkeletonShadowCaster : Component2D
{
    internal SkeletonShadowCaster(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    /// <summary>Return the entity's native SkeletonShadowCaster wrapper, throwing if absent.</summary>
    public static SkeletonShadowCaster Of(Entity entity) =>
        ComponentRegistry.TryGet<SkeletonShadowCaster>(entity, out var caster)
            ? caster!
            : throw new InvalidOperationException("Entity does not have a SkeletonShadowCaster component.");

    /// <summary>
    /// Optional bounding-box slot name used as the shadow silhouette, or null
    /// to compute the convex hull over all visible attachments.
    /// </summary>
    public string? SourceSlot
    {
        get
        {
            string slot = Animation2DInterop.ReadUtf8(
                (ptr, cap, len) => NativeMethods.acacia_skeleton_shadow_caster_get_source_slot(Entity, ptr, cap, len),
                "SkeletonShadowCaster source slot read failed"
            );
            return slot.Length == 0 ? null : slot;
        }
        set =>
            Animation2DInterop.WriteUtf8(
                value ?? string.Empty,
                (ptr, len) => NativeMethods.acacia_skeleton_shadow_caster_set_source_slot(Entity, ptr, len),
                "SkeletonShadowCaster source slot write failed"
            );
    }
}
