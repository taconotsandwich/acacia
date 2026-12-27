#nullable enable

namespace Acacia.Engine.Animation2D;

/// <summary>
/// Binds an ordinary 2D child node's <see cref="Transform2D"/> to one bone of
/// the nearest ancestor <see cref="Animator2D"/>.
/// </summary>
public sealed partial class TransformAnimationTarget2D : Component2D
{
    internal TransformAnimationTarget2D(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    /// <summary>Return the entity's native TransformAnimationTarget2D wrapper, throwing if absent.</summary>
    public static TransformAnimationTarget2D Of(Entity entity) =>
        ComponentRegistry.TryGet<TransformAnimationTarget2D>(entity, out var target)
            ? target!
            : throw new InvalidOperationException("Entity does not have a TransformAnimationTarget2D component.");

    /// <summary>Index of the bone in the nearest ancestor <see cref="Animator2D"/>.</summary>
    public unsafe ushort BoneIndex
    {
        get
        {
            ushort index = 0;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_transform_animation_target2d_get_bone_index(Entity, (IntPtr)(&index)),
                "TransformAnimationTarget2D bone index read failed"
            );
            return index;
        }
        set =>
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_transform_animation_target2d_set_bone_index(Entity, value),
                "TransformAnimationTarget2D bone index write failed"
            );
    }

    /// <summary>Import scale multiplier applied to the bone's local translation and scale.</summary>
    public unsafe float ImportScale
    {
        get
        {
            float scale = 0f;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_transform_animation_target2d_get_import_scale(Entity, (IntPtr)(&scale)),
                "TransformAnimationTarget2D import scale read failed"
            );
            return scale;
        }
        set
        {
            RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_transform_animation_target2d_set_import_scale(Entity, value),
                "TransformAnimationTarget2D import scale write failed"
            );
        }
    }
}
