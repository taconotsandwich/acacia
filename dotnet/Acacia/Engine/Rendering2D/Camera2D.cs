#nullable enable
using System.Numerics;
using Acacia.Engine.Mathematics;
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
    internal Camera2D(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    private unsafe FfiCamera2D ReadNativeCamera()
    {
        EntityGuards.EnsureAlive(Entity);
        FfiCamera2D data;
        ThrowIfFailed(NativeMethods.acacia_camera2d_get(Entity, (nint)(&data)), "failed to read Camera2D");
        return data;
    }

    private unsafe void WriteNativeCamera(FfiCamera2D data)
    {
        EntityGuards.EnsureAlive(Entity);
        ThrowIfFailed(NativeMethods.acacia_camera2d_set(Entity, (nint)(&data)), "failed to write Camera2D");
    }

    /// <summary>Return the entity's native Camera2D wrapper, throwing if absent.</summary>
    public static Camera2D Of(Entity entity)
    {
        EntityGuards.EnsureAlive(entity);
        return ComponentRegistry.TryGet<Camera2D>(entity, out var camera)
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

    /// <summary>
    /// Target texture for this camera (<see cref="TextureKind.RuntimeRenderTexture"/> or
    /// <see cref="TextureKind.RenderTexture"/>).
    /// <see cref="TextureRef.Empty"/> renders to the frame target.
    /// </summary>
    /// <exception cref="ArgumentException">
    /// The reference names an imported or runtime texture rather than a render texture or render texture asset.
    /// </exception>
    /// <exception cref="InvalidOperationException">
    /// The referenced render texture uses <see cref="TextureFormat.R32Float"/>, which cannot be a color target.
    /// </exception>
    public TextureRef TargetTexture
    {
        get
        {
            unsafe
            {
                return TextureRef.FromFfi(ReadNativeCamera().TargetTexture);
            }
        }
        set
        {
            if (value.Kind is TextureKind.Texture or TextureKind.RuntimeTexture)
                throw new ArgumentException(
                    $"Camera target texture must be a render texture or render texture asset, not {value.Kind}.",
                    nameof(value)
                );

            unsafe
            {
                FfiCamera2D data = ReadNativeCamera();
                data.TargetTexture = value.ToFfi();
                WriteNativeCamera(data);
            }
        }
    }

    /// <summary>
    /// Optional entity whose world transform samples zones for this camera instead of the camera's own transform.
    /// </summary>
    public Entity? ZoneAnchor
    {
        get
        {
            unsafe
            {
                FfiCamera2D data = ReadNativeCamera();
                return data.ZoneAnchor.Bits == 0 ? null : data.ZoneAnchor;
            }
        }
        set
        {
            if (value is { } anchor && anchor.Bits == 0)
                throw new InvalidEntityException(default);
            unsafe
            {
                FfiCamera2D data = ReadNativeCamera();
                data.ZoneAnchor = value ?? default;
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

    /// <summary>
    /// The 2D renderer this camera draws with, or <see cref="AssetRef{T}.Empty"/> for the project's
    /// default 2D renderer. If the asset is unknown, belongs to another camera kind, or is absent in
    /// the active quality level, an error is reported in the log and the default 2D renderer is used.
    /// </summary>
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

    /// <summary>How this camera sizes its projection and render target.</summary>
    public PixelScalingMode ScalingMode
    {
        get
        {
            unsafe
            {
                var mode = (PixelScalingMode)ReadNativeCamera().ScalingMode;
                EnumGuards.ThrowIfUndefined(mode, nameof(ScalingMode));
                return mode;
            }
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            unsafe
            {
                FfiCamera2D data = ReadNativeCamera();
                data.ScalingMode = (byte)value;
                WriteNativeCamera(data);
            }
        }
    }

    /// <summary>Virtual reference resolution in pixels used by pixel-perfect scaling modes.</summary>
    public Vector2Int ReferenceResolution
    {
        get
        {
            unsafe
            {
                FfiCamera2D data = ReadNativeCamera();
                return new Vector2Int((int)data.ReferenceWidth, (int)data.ReferenceHeight);
            }
        }
        set
        {
            if (value.X <= 0 || value.Y <= 0)
            {
                throw new ArgumentOutOfRangeException(
                    nameof(value),
                    value,
                    "ReferenceResolution width and height must be greater than zero."
                );
            }
            unsafe
            {
                FfiCamera2D data = ReadNativeCamera();
                data.ReferenceWidth = (uint)value.X;
                data.ReferenceHeight = (uint)value.Y;
                WriteNativeCamera(data);
            }
        }
    }

    /// <summary>
    /// How a pixel-perfect camera fits <see cref="ReferenceResolution"/> into an output viewport.
    /// </summary>
    public PixelFramingMode FramingMode
    {
        get
        {
            unsafe
            {
                var mode = (PixelFramingMode)ReadNativeCamera().FramingMode;
                EnumGuards.ThrowIfUndefined(mode, nameof(FramingMode));
                return mode;
            }
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            unsafe
            {
                FfiCamera2D data = ReadNativeCamera();
                data.FramingMode = (byte)value;
                WriteNativeCamera(data);
            }
        }
    }

    private const byte UnsetSettingRaw = byte.MaxValue;

    /// <summary>
    /// Per-camera texel-grid snapping override. <see langword="null"/> uses the project's
    /// default 2D renderer setting (<see cref="AcaciaRenderer2DAsset.PixelSnapMode"/>);
    /// <see cref="Rendering2D.PixelSnapMode.None"/> turns snapping off for this camera.
    /// </summary>
    public PixelSnapMode? PixelSnapMode
    {
        get
        {
            unsafe
            {
                byte raw = ReadNativeCamera().PixelSnapMode;
                if (raw == UnsetSettingRaw)
                    return null;
                var mode = (PixelSnapMode)raw;
                EnumGuards.ThrowIfUndefined(mode, nameof(PixelSnapMode));
                return mode;
            }
        }
        set
        {
            if (value.HasValue)
                EnumGuards.ThrowIfUndefined(value.Value, nameof(value));
            unsafe
            {
                FfiCamera2D data = ReadNativeCamera();
                data.PixelSnapMode = value.HasValue ? (byte)value.Value : UnsetSettingRaw;
                WriteNativeCamera(data);
            }
        }
    }

    /// <summary>
    /// Per-camera virtual-target upscale filter override for
    /// <see cref="PixelScalingMode.PixelPerfectViewport"/> cameras. <see langword="null"/> uses
    /// the project's default 2D renderer setting (<see cref="AcaciaRenderer2DAsset.UpscaleFilter"/>);
    /// <see cref="PixelUpscaleFilter.Nearest"/> forces nearest-neighbour filtering for this camera.
    /// </summary>
    public PixelUpscaleFilter? UpscaleFilter
    {
        get
        {
            unsafe
            {
                byte raw = ReadNativeCamera().UpscaleFilter;
                if (raw == UnsetSettingRaw)
                    return null;
                var filter = (PixelUpscaleFilter)raw;
                EnumGuards.ThrowIfUndefined(filter, nameof(UpscaleFilter));
                return filter;
            }
        }
        set
        {
            if (value.HasValue)
                EnumGuards.ThrowIfUndefined(value.Value, nameof(value));
            unsafe
            {
                FfiCamera2D data = ReadNativeCamera();
                data.UpscaleFilter = value.HasValue ? (byte)value.Value : UnsetSettingRaw;
                WriteNativeCamera(data);
            }
        }
    }

    /// <summary>
    /// Whether <see cref="PixelScalingMode.PixelPerfectViewport"/> overscans the virtual render
    /// target by one texel per border on the virtual texel grid and pans smoothly at output
    /// pixel resolution via sub-texel composite UV offset.
    /// </summary>
    public bool SmoothCamera
    {
        get
        {
            unsafe
            {
                return ReadNativeCamera().SmoothCamera != 0;
            }
        }
        set
        {
            unsafe
            {
                FfiCamera2D data = ReadNativeCamera();
                data.SmoothCamera = value ? (byte)1 : (byte)0;
                WriteNativeCamera(data);
            }
        }
    }

    /// <summary>Project a world-space point to screen coordinates in pixels, origin top-left.</summary>
    public Vector2 WorldToScreenPoint(Vector2 worldPoint)
    {
        RuntimeReferenceGuards.RequireFinite(worldPoint, nameof(worldPoint));
        EntityGuards.EnsureAlive(Entity);
        TransformFrameCache.CommitPendingWrites();
        unsafe
        {
            var nativeWorldPoint = new Vec2 { X = worldPoint.X, Y = worldPoint.Y };
            Vec2 result;
            var status = NativeMethods.acacia_camera2d_world_to_screen(
                Entity,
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
        EntityGuards.EnsureAlive(Entity);
        TransformFrameCache.CommitPendingWrites();
        unsafe
        {
            var nativeScreenPoint = new Vec2 { X = screenPoint.X, Y = screenPoint.Y };
            Vec2 result;
            var status = NativeMethods.acacia_camera2d_screen_to_world(
                Entity,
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
        EntityGuards.EnsureAlive(Entity);
        unsafe
        {
            var size = new Vec2 { X = worldSize.X, Y = worldSize.Y };
            float zoom;
            ThrowIfFailed(
                NativeMethods.acacia_camera2d_fit_zoom(Entity, (nint)(&size), (nint)(&zoom)),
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
