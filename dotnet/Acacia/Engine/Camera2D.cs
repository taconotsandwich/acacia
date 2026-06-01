#nullable enable
using System.Numerics;

namespace Acacia.Engine;

/// <summary>
/// 2D camera component. Wraps the native <c>Camera2D</c> backed by
/// <c>acacia_sprite::Camera2D</c>. Mirrors <see cref="Camera3D"/> for the
/// 2D render pipeline.
/// </summary>
public sealed partial class Camera2D : Component2D
{
    internal Camera2D(EntityRef entity) { Entity = entity; Transform2D = Transform2D.For(entity.Inner); }

    /// <summary>Return the entity's native Camera2D wrapper, throwing if absent.</summary>
    public static Camera2D Of(EntityRef entity) =>
        ComponentRegistry.TryGet<Camera2D>(entity.Inner, out var camera)
            ? camera!
            : throw new InvalidOperationException("Entity does not have a Camera2D component.");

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
                NativeMethods.acacia_camera2d_get(Entity.Inner, (nint)(&data));
                return new Vector4(data.BackgroundColorR, data.BackgroundColorG, data.BackgroundColorB, data.BackgroundColorA);
            }
        }
        set
        {
            unsafe
            {
                FfiCamera2D data;
                NativeMethods.acacia_camera2d_get(Entity.Inner, (nint)(&data));
                data.BackgroundColorR = value.X;
                data.BackgroundColorG = value.Y;
                data.BackgroundColorB = value.Z;
                data.BackgroundColorA = value.W;
                NativeMethods.acacia_camera2d_set(Entity.Inner, (nint)(&data));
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
                NativeMethods.acacia_camera2d_get(Entity.Inner, (nint)(&data));
                return data.Zoom;
            }
        }
        set
        {
            unsafe
            {
                FfiCamera2D data;
                NativeMethods.acacia_camera2d_get(Entity.Inner, (nint)(&data));
                data.Zoom = value;
                NativeMethods.acacia_camera2d_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    /// <summary>Priority used by the 2D renderer when selecting the active camera.</summary>
    public int Priority
    {
        get
        {
            unsafe
            {
                FfiCamera2D data;
                NativeMethods.acacia_camera_2d_get(Entity.Inner, (nint)(&data));
                return data.Priority;
            }
        }
        set
        {
            unsafe
            {
                FfiCamera2D data;
                NativeMethods.acacia_camera_2d_get(Entity.Inner, (nint)(&data));
                data.Priority = value;
                NativeMethods.acacia_camera_2d_set(Entity.Inner, (nint)(&data));
            }
        }
    }
}
