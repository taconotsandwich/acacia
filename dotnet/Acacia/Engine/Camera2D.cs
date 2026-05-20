#nullable enable
using System.Numerics;

namespace Acacia.Engine;

/// <summary>
/// 2D camera component. Wraps the native <c>Camera2D</c> backed by
/// <c>acacia_sprite::Camera2D</c>. Mirrors <see cref="Camera"/> for the
/// 2D render pipeline.
/// </summary>
public sealed partial class Camera2D : Component
{
    internal Camera2D(EntityRef entity) { Entity = entity; Transform = new Transform(entity.Inner); }

    /// <summary>
    /// Wrap an entity's Camera2D for FFI access. The wrapper itself is always
    /// valid; reading or writing its properties will only succeed if the
    /// underlying entity actually carries a <c>Camera2D</c> component (declare
    /// it in the scene file or insert it via the editor).
    /// </summary>
    /// <remarks>
    /// 2D camera isn't yet exposed through <see cref="Component.Get{T}"/> /
    /// <see cref="Component.Require{T}"/> (those go through the auto-generated
    /// <c>ManagedComponentKind</c> table, which currently only covers 3D
    /// components). Use this helper from a script when you know a node has a
    /// <c>Camera2D</c> attached. Parallel to <see cref="Rigidbody2D.Of"/>.
    /// </remarks>
    public static Camera2D Of(EntityRef entity) => new(entity);

    /// <summary>
    /// Solid-color background the 2D pipeline clears the camera surface to
    /// each frame. Components are linear RGBA in <c>[0,1]</c>.
    /// </summary>
    public Vector4 Background
    {
        get
        {
            unsafe
            {
                FfiCamera2D data;
                NativeMethods.acacia_camera_2d_get(Entity.Inner, (nint)(&data));
                return new Vector4(data.BackgroundColorR, data.BackgroundColorG, data.BackgroundColorB, data.BackgroundColorA);
            }
        }
        set
        {
            unsafe
            {
                FfiCamera2D data;
                NativeMethods.acacia_camera_2d_get(Entity.Inner, (nint)(&data));
                data.BackgroundColorR = value.X;
                data.BackgroundColorG = value.Y;
                data.BackgroundColorB = value.Z;
                data.BackgroundColorA = value.W;
                NativeMethods.acacia_camera_2d_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    /// <summary>
    /// Orthographic zoom factor. Larger values shrink the visible world
    /// region (i.e. zoom in); smaller values expand it.
    /// </summary>
    public float Zoom
    {
        get
        {
            unsafe
            {
                FfiCamera2D data;
                NativeMethods.acacia_camera_2d_get(Entity.Inner, (nint)(&data));
                return data.Zoom;
            }
        }
        set
        {
            unsafe
            {
                FfiCamera2D data;
                NativeMethods.acacia_camera_2d_get(Entity.Inner, (nint)(&data));
                data.Zoom = value;
                NativeMethods.acacia_camera_2d_set(Entity.Inner, (nint)(&data));
            }
        }
    }
}
