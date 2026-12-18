#nullable enable
using System.Numerics;
using Acacia.Engine.Cameras;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering2D;
using Acacia.Engine.Serialization;
using Acacia.Engine.Zones;

namespace Acacia.Engine.Rendering2D;

/// <summary>
/// 2D camera component. Wraps the native <c>Camera2D</c> backed by
/// <c>acacia_render2d::Camera2D</c>. Mirrors <c>Camera3D</c> for the
/// 2D render pipeline.
/// </summary>
public sealed partial class Camera2D : Component2D
{
    internal Camera2D(EntityRef entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity.Inner);
    }

    private unsafe FfiCamera2D ReadNativeCamera()
    {
        EntityGuards.EnsureAlive(Entity.Inner);
        FfiCamera2D data;
        ThrowIfFailed(NativeMethods.acacia_camera2d_get(Entity.Inner, (nint)(&data)), "failed to read Camera2D");
        return data;
    }

    private unsafe void WriteNativeCamera(FfiCamera2D data)
    {
        EntityGuards.EnsureAlive(Entity.Inner);
        ThrowIfFailed(NativeMethods.acacia_camera2d_set(Entity.Inner, (nint)(&data)), "failed to write Camera2D");
    }

    /// <summary>Return the entity's native Camera2D wrapper, throwing if absent.</summary>
    public static Camera2D Of(EntityRef entity)
    {
        EntityGuards.EnsureAlive(entity.Inner);
        return ComponentRegistry.TryGet<Camera2D>(entity.Inner, out var camera)
            ? camera!
            : throw new InvalidOperationException("Entity does not have a Camera2D component.");
    }

    /// <summary>
    /// Solid-color background the 2D pipeline clears the camera surface to
    /// each frame. Components are linear RGBA in <c>[0,1]</c>.
    /// </summary>
    public Vector4 BackgroundColor
    {
        get
        {
            unsafe
            {
                FfiCamera2D data = ReadNativeCamera();
                return new Vector4(
                    data.BackgroundColorR,
                    data.BackgroundColorG,
                    data.BackgroundColorB,
                    data.BackgroundColorA
                );
            }
        }
        set
        {
            RuntimeReferenceGuards.RequireFiniteUnitColor(value, nameof(value));
            unsafe
            {
                FfiCamera2D data = ReadNativeCamera();
                data.BackgroundColorR = value.X;
                data.BackgroundColorG = value.Y;
                data.BackgroundColorB = value.Z;
                data.BackgroundColorA = value.W;
                WriteNativeCamera(data);
            }
        }
    }

    /// <summary>How this camera clears its target before rendering.</summary>
    public CameraClearMode ClearMode
    {
        get
        {
            unsafe
            {
                var mode = (CameraClearMode)ReadNativeCamera().ClearMode;
                EnumGuards.ThrowIfUndefined(mode, nameof(ClearMode));
                return mode;
            }
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            unsafe
            {
                FfiCamera2D data = ReadNativeCamera();
                data.ClearMode = (byte)value;
                WriteNativeCamera(data);
            }
        }
    }

    /// <summary>Normalized viewport rectangle (x, y, width, height).</summary>
    public CameraViewport Viewport
    {
        get
        {
            unsafe
            {
                return CameraViewport.FromNative(ReadNativeCamera());
            }
        }
        set
        {
            value.Validate(nameof(value));
            unsafe
            {
                FfiCamera2D data = ReadNativeCamera();
                value.WriteTo(ref data);
                WriteNativeCamera(data);
            }
        }
    }

    /// <summary>Bitmask controlling which layers this camera renders.</summary>
    public RenderLayerMask CullingMask
    {
        get
        {
            unsafe
            {
                return ReadNativeCamera().CullingMask;
            }
        }
        set
        {
            unsafe
            {
                FfiCamera2D data = ReadNativeCamera();
                data.CullingMask = value;
                WriteNativeCamera(data);
            }
        }
    }

    public ZoneLayerMask ZoneLayers
    {
        get
        {
            unsafe
            {
                return ReadNativeCamera().ZoneLayers;
            }
        }
        set
        {
            unsafe
            {
                var data = ReadNativeCamera();
                data.ZoneLayers = value;
                WriteNativeCamera(data);
            }
        }
    }

    /// <summary>RenderTexture target for this camera. Null renders to the frame target.</summary>
    public RenderTexture? TargetTexture
    {
        get
        {
            unsafe
            {
                ulong handle = ReadNativeCamera().TargetTexture;
                return handle == 0 ? null : RenderTexture.WrapBorrowed(handle);
            }
        }
        set
        {
            unsafe
            {
                if (value is { CanUseAsCameraTarget: false })
                    throw new InvalidOperationException(
                        "R32Float RenderTexture cannot be used as a camera color target."
                    );

                FfiCamera2D data = ReadNativeCamera();
                data.TargetTexture = value?.Handle ?? 0;
                WriteNativeCamera(data);
            }
        }
    }

    /// <summary>
    /// Optional entity whose world transform samples zones for this camera instead of the camera's own transform.
    /// </summary>
    public EntityRef? ZoneAnchor
    {
        get
        {
            unsafe
            {
                FfiCamera2D data = ReadNativeCamera();
                return data.ZoneAnchor.Bits == 0 ? null : new EntityRef(data.ZoneAnchor);
            }
        }
        set
        {
            if (value is { } anchor && anchor.Inner.Bits == 0)
                throw new InvalidEntityException(0);
            unsafe
            {
                FfiCamera2D data = ReadNativeCamera();
                data.ZoneAnchor = value?.Inner ?? default;
                WriteNativeCamera(data);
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
                return ReadNativeCamera().Zoom;
            }
        }
        set
        {
            RuntimeReferenceGuards.RequirePositive(value, nameof(value));
            unsafe
            {
                FfiCamera2D data = ReadNativeCamera();
                data.Zoom = value;
                WriteNativeCamera(data);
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
                return ReadNativeCamera().Priority;
            }
        }
        set
        {
            unsafe
            {
                FfiCamera2D data = ReadNativeCamera();
                data.Priority = value;
                WriteNativeCamera(data);
            }
        }
    }

    /// <summary>The 2D renderer this camera draws with, or Empty for the project default.</summary>
    public AssetRef<AcaciaRenderer2DAsset> Renderer
    {
        get
        {
            unsafe
            {
                FfiCamera2D data = ReadNativeCamera();
                Guid id = UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(data.RendererId, 16));
                return id == Guid.Empty
                    ? AssetRef<AcaciaRenderer2DAsset>.Empty
                    : AssetRef<AcaciaRenderer2DAsset>.From(id);
            }
        }
        set
        {
            unsafe
            {
                FfiCamera2D data = ReadNativeCamera();
                UuidConvert.ToBigEndian(value.Id.Value, new Span<byte>(data.RendererId, 16));
                WriteNativeCamera(data);
            }
        }
    }

    /// <summary>Project a world-space point to screen coordinates in pixels, origin top-left.</summary>
    public Vector2 WorldToScreenPoint(Vector2 worldPoint)
    {
        RuntimeReferenceGuards.RequireFinite(worldPoint, nameof(worldPoint));
        EntityGuards.EnsureAlive(Entity.Inner);
        unsafe
        {
            var nativeWorldPoint = new Vec2 { X = worldPoint.X, Y = worldPoint.Y };
            Vec2 result;
            var status = NativeMethods.acacia_camera2d_world_to_screen(
                Entity.Inner,
                (nint)(&nativeWorldPoint),
                (nint)(&result)
            );
            ThrowIfFailed(status, "failed to project Camera2D world point");
            return new Vector2(result.X, result.Y);
        }
    }

    /// <summary>Unproject a screen-space pixel point, origin top-left, into world space.</summary>
    public Vector2 ScreenToWorldPoint(Vector2 screenPoint)
    {
        RuntimeReferenceGuards.RequireFinite(screenPoint, nameof(screenPoint));
        EntityGuards.EnsureAlive(Entity.Inner);
        unsafe
        {
            var nativeScreenPoint = new Vec2 { X = screenPoint.X, Y = screenPoint.Y };
            Vec2 result;
            var status = NativeMethods.acacia_camera2d_screen_to_world(
                Entity.Inner,
                (nint)(&nativeScreenPoint),
                (nint)(&result)
            );
            ThrowIfFailed(status, "failed to unproject Camera2D screen point");
            return new Vector2(result.X, result.Y);
        }
    }

    /// <summary>
    /// Set Zoom to fit the complete positive world-space extent into Viewport.
    /// Uses current physical output size and project pixels per unit, including Retina scaling.
    /// Call again after resizing the window or changing Viewport.
    /// </summary>
    public void FitViewport(Vector2 worldSize)
    {
        RuntimeReferenceGuards.RequireFinite(worldSize, nameof(worldSize));
        if (worldSize.X <= 0f || worldSize.Y <= 0f)
            throw new ArgumentOutOfRangeException(nameof(worldSize), "World size must be greater than zero.");
        EntityGuards.EnsureAlive(Entity.Inner);
        unsafe
        {
            var size = new Vec2 { X = worldSize.X, Y = worldSize.Y };
            float zoom;
            ThrowIfFailed(
                NativeMethods.acacia_camera2d_fit_zoom(Entity.Inner, (nint)(&size), (nint)(&zoom)),
                "failed to fit Camera2D viewport"
            );
            Zoom = zoom;
        }
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
