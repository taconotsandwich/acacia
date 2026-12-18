using System.Numerics;
using Acacia.Engine.Cameras;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering3D;
using Acacia.Engine.Serialization;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW
using Acacia.Engine.Window;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
using Acacia.Engine.Cameras2D;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
using Acacia.Engine.Cameras3D;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
using Acacia.Engine.Rendering2D;
#endif

namespace Acacia.Engine.UI;

/// <summary>
/// A UICanvas component attached to an entity. Controls the render mode
/// and sort order for an in-world or screen-space UI document.
/// </summary>
public sealed partial class UICanvas : Component
{
    private UIPresentation? _presentation;

    internal UICanvas(EntityRef entity)
    {
        Entity = entity;
    }

    public UIPresentation Presentation => _presentation ??= new UIPresentation(Entity);

    /// <summary>
    /// Add a UICanvas component to an entity at runtime. The document asset is
    /// identified by its UUID (as registered in the project's asset registry).
    /// Returns a <see cref="UICanvas"/> wrapper for the newly added component.
    /// </summary>
    public static UICanvas Add(
        EntityRef entity,
        Guid documentId,
        RenderMode mode,
        CanvasScaleMode scaleMode,
        Vector2 referenceResolution,
        CanvasScreenMatchMode screenMatchMode,
        float matchWidthOrHeight,
        WindowId? targetWindow = null,
        byte sortLayer = 1,
        short sortOrder = 0,
        CameraRef? targetCamera = null,
        UIWorldPlacement? worldPlacement = null
    )
    {
        RequireDocumentId(documentId);
        EnumGuards.ThrowIfUndefined(mode, nameof(mode));
        EnumGuards.ThrowIfUndefined(scaleMode, nameof(scaleMode));
        EnumGuards.ThrowIfUndefined(screenMatchMode, nameof(screenMatchMode));
        RequirePositiveFinite(referenceResolution, nameof(referenceResolution));
        RequireMatchWidthOrHeight(matchWidthOrHeight, nameof(matchWidthOrHeight));
        RequireScreenSpaceCameraTarget(mode, targetCamera);
        RequireWorldSpacePlacement(mode, worldPlacement);
        if (targetCamera.HasValue)
            EntityGuards.EnsureAlive(targetCamera.Value.Inner.Inner);
        if (worldPlacement.HasValue)
            EntityGuards.EnsureAlive(worldPlacement.Value.Inner.Inner);
        EntityGuards.EnsureAlive(entity.Inner);
        unsafe
        {
            FfiUICanvas data = default;
            UuidConvert.ToBigEndian(documentId, new Span<byte>(data.DocumentId, 16));
            data.RenderMode = (byte)mode;
            data.ScaleMode = (byte)scaleMode;
            data.TargetWindow = (targetWindow ?? WindowId.Primary).Value;
            data.SortLayer = sortLayer;
            data.SortOrder = sortOrder;
            data.TargetCamera = targetCamera.HasValue ? targetCamera.Value.Inner.Inner.Bits : 0;
            data.WorldPlacement = worldPlacement.HasValue ? worldPlacement.Value.Inner.Inner.Bits : 0;
            data.ReferenceResolutionX = referenceResolution.X;
            data.ReferenceResolutionY = referenceResolution.Y;
            data.ScreenMatchMode = (byte)screenMatchMode;
            data.MatchWidthOrHeight = matchWidthOrHeight;
            data.PixelsPerUnit = 100.0f;
            data.WorldSizeX = 1.0f;
            data.WorldSizeY = 1.0f;
            data.DepthTest = 1;
            data.FaceCamera = 0;
            ThrowIfFailed(NativeMethods.acacia_ui_canvas_add(entity.Inner, (nint)(&data)), "Failed to add UICanvas");
        }
        return new UICanvas(entity);
    }

    /// <summary>Remove the UICanvas component from an entity.</summary>
    public static void Remove(EntityRef entity)
    {
        EntityGuards.EnsureAlive(entity.Inner);
        ThrowIfFailed(NativeMethods.acacia_ui_canvas_remove(entity.Inner), "Failed to remove UICanvas");
    }

    /// <summary>Get or set the UI document asset UUID used by this canvas.</summary>
    public Guid DocumentId
    {
        get
        {
            var data = ReadData();
            unsafe
            {
                return UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(data.DocumentId, 16));
            }
        }
        set
        {
            RequireDocumentId(value);
            var data = ReadData();
            unsafe
            {
                UuidConvert.ToBigEndian(value, new Span<byte>(data.DocumentId, 16));
            }
            WriteData(data);
        }
    }

    /// <summary>Get or set the render mode of this canvas.</summary>
    public RenderMode Mode
    {
        get
        {
            var data = ReadData();
            var mode = (RenderMode)data.RenderMode;
            EnumGuards.ThrowIfUndefined(mode, nameof(Mode));
            return mode;
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            var data = ReadData();
            data.RenderMode = (byte)value;
            WriteData(data);
        }
    }

    public CanvasScaleMode ScaleMode
    {
        get
        {
            var data = ReadData();
            var mode = (CanvasScaleMode)data.ScaleMode;
            EnumGuards.ThrowIfUndefined(mode, nameof(ScaleMode));
            return mode;
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            var data = ReadData();
            data.ScaleMode = (byte)value;
            WriteData(data);
        }
    }

    /// <summary>Window that receives this canvas when using a screen-space render mode.</summary>
    public WindowId TargetWindow
    {
        get => new(ReadData().TargetWindow);
        set
        {
            var data = ReadData();
            data.TargetWindow = value.Value;
            WriteData(data);
        }
    }

    /// <summary>Engine-wide sort layer index. Higher layers render after lower layers.</summary>
    public byte SortLayer
    {
        get => ReadData().SortLayer;
        set
        {
            var data = ReadData();
            data.SortLayer = value;
            WriteData(data);
        }
    }

    /// <summary>
    /// Get or set the sort order within <see cref="SortLayer"/>. Higher values render on top of lower values.
    /// </summary>
    public short SortOrder
    {
        get => ReadData().SortOrder;
        set
        {
            var data = ReadData();
            data.SortOrder = value;
            WriteData(data);
        }
    }

    /// <summary>
    /// Camera used by <see cref="RenderMode.ScreenSpaceCamera"/>. Required for camera-space canvases.
    /// </summary>
    public CameraRef? TargetCamera
    {
        get
        {
            var data = ReadData();
            if (data.TargetCamera == 0)
                return null;
            var entity = new Entity { Bits = data.TargetCamera };
            EntityGuards.EnsureAlive(entity);
            return CameraRef.FromEntityUnchecked(new EntityRef(entity));
        }
        set
        {
            if (value.HasValue)
                EntityGuards.EnsureAlive(value.Value.Inner.Inner);
            var data = ReadData();
            data.TargetCamera = value.HasValue ? value.Value.Inner.Inner.Bits : 0;
            WriteData(data);
        }
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
    public void SetTargetCamera(Camera3D? camera) => TargetCamera = camera is null ? null : CameraRef.From(camera);
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
    public void SetTargetCamera(Camera2D? camera) => TargetCamera = camera is null ? null : CameraRef.From(camera);
#endif

    /// <summary>Node placement used by <see cref="RenderMode.WorldSpace"/>.</summary>
    public UIWorldPlacement? WorldPlacement
    {
        get
        {
            var data = ReadData();
            if (data.WorldPlacement == 0)
                return null;
            var entity = new Entity { Bits = data.WorldPlacement };
            EntityGuards.EnsureAlive(entity);
            return UIWorldPlacement.FromEntityUnchecked(new EntityRef(entity));
        }
        set
        {
            if (value.HasValue)
                EntityGuards.EnsureAlive(value.Value.Inner.Inner);
            var data = ReadData();
            data.WorldPlacement = value.HasValue ? value.Value.Inner.Inner.Bits : 0;
            WriteData(data);
        }
    }

    public Vector2 ReferenceResolution
    {
        get
        {
            var data = ReadData();
            return new Vector2(data.ReferenceResolutionX, data.ReferenceResolutionY);
        }
        set
        {
            RequirePositiveFinite(value, nameof(value));
            var data = ReadData();
            data.ReferenceResolutionX = value.X;
            data.ReferenceResolutionY = value.Y;
            WriteData(data);
        }
    }

    public CanvasScreenMatchMode ScreenMatchMode
    {
        get
        {
            var data = ReadData();
            var mode = (CanvasScreenMatchMode)data.ScreenMatchMode;
            EnumGuards.ThrowIfUndefined(mode, nameof(ScreenMatchMode));
            return mode;
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            var data = ReadData();
            data.ScreenMatchMode = (byte)value;
            WriteData(data);
        }
    }

    public float MatchWidthOrHeight
    {
        get => ReadData().MatchWidthOrHeight;
        set
        {
            RequireMatchWidthOrHeight(value, nameof(value));
            var data = ReadData();
            data.MatchWidthOrHeight = value;
            WriteData(data);
        }
    }

    /// <summary>UI pixels represented by one world unit for world-space canvases.</summary>
    public float PixelsPerUnit
    {
        get => ReadData().PixelsPerUnit;
        set
        {
            if (!float.IsFinite(value) || value <= 0f)
                throw new ArgumentOutOfRangeException(
                    nameof(value),
                    "PixelsPerUnit must be finite and greater than zero."
                );
            var data = ReadData();
            data.PixelsPerUnit = value;
            WriteData(data);
        }
    }

    /// <summary>World-space canvas size in world units.</summary>
    public Vector2 WorldSize
    {
        get
        {
            var data = ReadData();
            return new Vector2(data.WorldSizeX, data.WorldSizeY);
        }
        set
        {
            if (!float.IsFinite(value.X) || !float.IsFinite(value.Y) || value.X <= 0f || value.Y <= 0f)
                throw new ArgumentOutOfRangeException(nameof(value), "WorldSize must be finite and greater than zero.");
            var data = ReadData();
            data.WorldSizeX = value.X;
            data.WorldSizeY = value.Y;
            WriteData(data);
        }
    }

    /// <summary>Whether world-space UI participates in depth testing.</summary>
    public bool DepthTest
    {
        get => ReadBoolByte(ReadData().DepthTest, nameof(DepthTest));
        set
        {
            var data = ReadData();
            data.DepthTest = value ? (byte)1 : (byte)0;
            WriteData(data);
        }
    }

    /// <summary>Whether world-space UI should face the active camera.</summary>
    public bool FaceCamera
    {
        get => ReadBoolByte(ReadData().FaceCamera, nameof(FaceCamera));
        set
        {
            var data = ReadData();
            data.FaceCamera = value ? (byte)1 : (byte)0;
            WriteData(data);
        }
    }

    /// <summary>
    /// Optional clock override name (<c>null</c> defaults by render mode: <see cref="Time.RealClock"/> in screen
    /// space, <see cref="Time.GameClock"/> in world space).
    /// </summary>
    public unsafe string? Clock
    {
        get
        {
            EntityGuards.EnsureAlive(Entity.Inner);
            string name = ClockNameCodec.ReadClockName(
                (ptr, cap, len) => NativeMethods.acacia_ui_canvas_get_clock(Entity.Inner, ptr, cap, len),
                status => ThrowIfFailed(status, "Failed to read UICanvas clock")
            );
            return name.Length == 0 ? null : name;
        }
        set
        {
            EntityGuards.EnsureAlive(Entity.Inner);
            ClockNameCodec.WriteClockName(
                value ?? string.Empty,
                allowEmpty: true,
                (ptr, len) => NativeMethods.acacia_ui_canvas_set_clock(Entity.Inner, ptr, len),
                status => ThrowIfFailed(status, "Failed to write UICanvas clock")
            );
        }
    }

    /// <summary>
    /// Resolved clock domain driving this canvas (<see cref="Clock"/> when set, otherwise
    /// <see cref="Time.RealClock"/> for screen space or <see cref="Time.GameClock"/> for world space).
    /// </summary>
    public unsafe string EffectiveClock
    {
        get
        {
            EntityGuards.EnsureAlive(Entity.Inner);
            return ClockNameCodec.ReadClockName(
                (ptr, cap, len) => NativeMethods.acacia_ui_canvas_get_effective_clock(Entity.Inner, ptr, cap, len),
                status => ThrowIfFailed(status, "Failed to read UICanvas effective clock")
            );
        }
    }

    private unsafe FfiUICanvas ReadData()
    {
        EntityGuards.EnsureAlive(Entity.Inner);
        FfiUICanvas data;
        ThrowIfFailed(NativeMethods.acacia_ui_canvas_get(Entity.Inner, (nint)(&data)), "Failed to read UICanvas");
        ValidateData(data);
        return data;
    }

    private unsafe void WriteData(FfiUICanvas data)
    {
        EntityGuards.EnsureAlive(Entity.Inner);
        ValidateData(data);
        ThrowIfFailed(NativeMethods.acacia_ui_canvas_set(Entity.Inner, (nint)(&data)), "Failed to write UICanvas");
    }

    private static void ValidateData(FfiUICanvas data)
    {
        var mode = (RenderMode)data.RenderMode;
        EnumGuards.ThrowIfUndefined(mode, nameof(FfiUICanvas.RenderMode));
        var scaleMode = (CanvasScaleMode)data.ScaleMode;
        EnumGuards.ThrowIfUndefined(scaleMode, nameof(FfiUICanvas.ScaleMode));
        var screenMatchMode = (CanvasScreenMatchMode)data.ScreenMatchMode;
        EnumGuards.ThrowIfUndefined(screenMatchMode, nameof(FfiUICanvas.ScreenMatchMode));
        RequireScreenSpaceCameraTarget(mode, data.TargetCamera);
        RequireWorldSpacePlacement(mode, data.WorldPlacement);
        unsafe
        {
            if (UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(data.DocumentId, 16)) == Guid.Empty)
                throw new InvalidOperationException("UICanvas document id must not be empty.");
        }
        if (
            !float.IsFinite(data.ReferenceResolutionX)
            || !float.IsFinite(data.ReferenceResolutionY)
            || data.ReferenceResolutionX <= 0f
            || data.ReferenceResolutionY <= 0f
        )
        {
            throw new InvalidOperationException("UICanvas reference resolution must be finite and greater than zero.");
        }
        if (!float.IsFinite(data.MatchWidthOrHeight) || data.MatchWidthOrHeight < 0f || data.MatchWidthOrHeight > 1f)
            throw new InvalidOperationException(
                "UICanvas match width or height must be finite and between zero and one."
            );
        if (!float.IsFinite(data.PixelsPerUnit) || data.PixelsPerUnit <= 0f)
            throw new InvalidOperationException("UICanvas pixels-per-unit must be finite and greater than zero.");
        if (
            !float.IsFinite(data.WorldSizeX)
            || !float.IsFinite(data.WorldSizeY)
            || data.WorldSizeX <= 0f
            || data.WorldSizeY <= 0f
        )
        {
            throw new InvalidOperationException("UICanvas world size must be finite and greater than zero.");
        }
        _ = ReadBoolByte(data.DepthTest, nameof(FfiUICanvas.DepthTest));
        _ = ReadBoolByte(data.FaceCamera, nameof(FfiUICanvas.FaceCamera));
    }

    private static bool ReadBoolByte(byte value, string name)
    {
        if (value > 1)
            throw new InvalidOperationException($"{name} must be 0 or 1.");
        return value != 0;
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }

    private static void RequireDocumentId(Guid documentId)
    {
        if (documentId == Guid.Empty)
            throw new ArgumentException("DocumentId must not be empty.", nameof(documentId));
    }

    private static void RequirePositiveFinite(Vector2 value, string paramName)
    {
        if (!float.IsFinite(value.X) || !float.IsFinite(value.Y) || value.X <= 0f || value.Y <= 0f)
            throw new ArgumentOutOfRangeException(paramName, "Value must contain finite values greater than zero.");
    }

    private static void RequireMatchWidthOrHeight(float value, string paramName)
    {
        if (!float.IsFinite(value) || value < 0f || value > 1f)
            throw new ArgumentOutOfRangeException(
                paramName,
                "MatchWidthOrHeight must be finite and between zero and one."
            );
    }

    private static void RequireScreenSpaceCameraTarget(RenderMode mode, CameraRef? targetCamera)
    {
        if (mode == RenderMode.ScreenSpaceCamera && !targetCamera.HasValue)
            throw new InvalidOperationException("ScreenSpaceCamera UICanvas requires a target camera.");
    }

    private static void RequireScreenSpaceCameraTarget(RenderMode mode, ulong targetCamera)
    {
        if (mode == RenderMode.ScreenSpaceCamera && targetCamera == 0)
            throw new InvalidOperationException("ScreenSpaceCamera UICanvas requires a target camera.");
    }

    private static void RequireWorldSpacePlacement(RenderMode mode, UIWorldPlacement? worldPlacement)
    {
        if (mode == RenderMode.WorldSpace && !worldPlacement.HasValue)
            throw new InvalidOperationException("WorldSpace UICanvas requires world placement.");
    }

    private static void RequireWorldSpacePlacement(RenderMode mode, ulong worldPlacement)
    {
        if (mode == RenderMode.WorldSpace && worldPlacement == 0)
            throw new InvalidOperationException("WorldSpace UICanvas requires world placement.");
    }

    /// <summary>
    /// Show <paramref name="texture"/> in <paramref name="element"/> of this
    /// canvas, where the element's image goes, in place of what its document
    /// says it draws.
    /// </summary>
    /// <remarks>
    /// The element is scaled into its box the way any image is and draws what
    /// the texture held at the end of the frame before, so a camera can draw
    /// into a texture this canvas shows. Showing another texture replaces the
    /// one shown. The element keeps showing it until <see cref="ClearImage"/>,
    /// until the texture is disposed, or until the canvas loads its document
    /// again.
    /// </remarks>
    /// <exception cref="ArgumentException">
    /// The element is not a live element of this canvas, the texture is not
    /// one of the default format, or something else already shows an image in
    /// the element. The element keeps what it showed.
    /// </exception>
    public void ShowImage(UIElementId element, RenderTexture texture)
    {
        ArgumentNullException.ThrowIfNull(texture);
        ulong handle = texture.Handle;
        EnsureImageElement(element);
        ThrowIfRefused(
            NativeMethods.acacia_ui_element_render_texture_set(Entity.Inner, element.Slot, element.Generation, handle),
            nameof(texture)
        );
    }

    /// <summary>
    /// Show the runtime <paramref name="texture"/> in
    /// <paramref name="element"/> of this canvas, where the element's image
    /// goes, in place of what its document says it draws.
    /// </summary>
    /// <remarks>
    /// The texture must be <see cref="TextureFormat.Rgba8UnormSrgb"/>, as
    /// <see cref="RuntimeTexture.FromImage"/> makes it by default, and applied while
    /// a GPU is present, so it has a GPU texture. The element is scaled into
    /// its box the way any image is and draws what the texture held at the end
    /// of the frame before, so new pixels applied to it show up. Showing
    /// another texture replaces the one shown. The element keeps showing it
    /// until <see cref="ClearImage"/>, until the texture is disposed, or until
    /// the canvas loads its document again.
    /// </remarks>
    /// <exception cref="ArgumentException">
    /// The element is not a live element of this canvas, the texture is not
    /// an applied Rgba8UnormSrgb texture, or something else already shows an image
    /// in the element. The element keeps what it showed.
    /// </exception>
    public void ShowImage(UIElementId element, RuntimeTexture texture)
    {
        ArgumentNullException.ThrowIfNull(texture);
        ulong handle = texture.Handle;
        EnsureImageElement(element);
        ThrowIfRefused(
            NativeMethods.acacia_ui_element_texture_set(Entity.Inner, element.Slot, element.Generation, handle),
            nameof(texture)
        );
    }

    /// <summary>
    /// Stop showing the image <paramref name="element"/> was handed, so it
    /// draws what its document says again. An element that was handed none is
    /// left as it is.
    /// </summary>
    /// <exception cref="ArgumentException">
    /// The element is not a live element of this canvas.
    /// </exception>
    public void ClearImage(UIElementId element)
    {
        EnsureImageElement(element);
        ThrowIfRefused(
            NativeMethods.acacia_ui_element_render_texture_set(Entity.Inner, element.Slot, element.Generation, 0),
            nameof(element)
        );
    }

    private void EnsureImageElement(UIElementId element)
    {
        if (element.IsNone)
            throw new ArgumentException("An image must be shown in an element.", nameof(element));
        EntityGuards.EnsureAlive(Entity.Inner);
    }

    private static void ThrowIfRefused(StatusCode status, string parameter)
    {
        if (status == StatusCode.InvalidArgument)
            throw new ArgumentException(NativeErrors.Describe("The element cannot show this image", status), parameter);
        ThrowIfFailed(status, "Failed to set a UICanvas element image");
    }

    /// <summary>
    /// The element of another canvas this canvas is drawn in, or <c>null</c>
    /// when it is drawn on its own window.
    /// </summary>
    /// <remarks>
    /// A mounted canvas is laid out in the element's content box and follows
    /// it as the host lays out, scrolls and resizes. It is drawn inside the
    /// host, clipped to that box, and takes the pointer, wheel, focus and
    /// keys the host routes to it there. Whatever the host draws over the
    /// element, its popups and menus included, stays over the mounted canvas
    /// and takes input first. The mounted canvas's own popups, menus and
    /// tooltips are the window's: they are placed against the window, drawn
    /// over everything the host draws and take input wherever they are.
    /// Where canvases mounted at one element, or at elements one inside
    /// another, overlap, the one drawn over the others takes the pointer; one
    /// mounted at an element is drawn over those mounted inside it. Tab moves
    /// focus into the canvas where its element is in the host's order, after
    /// what the element holds, and on out to what the host wrote next.
    /// While mounted, the canvas is drawn on its host's window rather than
    /// <see cref="TargetWindow"/>.
    /// </remarks>
    /// <exception cref="ArgumentException">
    /// The mount names no element, its host is not a live canvas, or its host
    /// is this canvas or is drawn inside it, which would draw the canvas inside
    /// itself. The canvas keeps the mount it had.
    /// </exception>
    public UICanvasMount? Mount
    {
        get
        {
            EntityGuards.EnsureAlive(Entity.Inner);
            FfiUICanvasMount data;
            unsafe
            {
                ThrowIfFailed(
                    NativeMethods.acacia_ui_canvas_mount_get(Entity.Inner, (nint)(&data)),
                    "Failed to read UICanvas mount"
                );
            }
            if (data.Host == 0)
                return null;
            var host = new Entity { Bits = data.Host };
            EntityGuards.EnsureAlive(host);
            return new UICanvasMount(new EntityRef(host), new UIElementId(data.ElementSlot, data.ElementGeneration));
        }
        set
        {
            FfiUICanvasMount data = default;
            if (value is { } mount)
            {
                if (mount.Element.IsNone)
                    throw new ArgumentException("A UICanvas mount must name an element.", nameof(value));
                EntityGuards.EnsureAlive(mount.Host.Inner);
                data.Host = mount.Host.Inner.Bits;
                data.ElementSlot = mount.Element.Slot;
                data.ElementGeneration = mount.Element.Generation;
            }
            EntityGuards.EnsureAlive(Entity.Inner);
            StatusCode status;
            unsafe
            {
                status = NativeMethods.acacia_ui_canvas_mount_set(Entity.Inner, (nint)(&data));
            }
            if (status == StatusCode.InvalidArgument)
                throw new ArgumentException(
                    NativeErrors.Describe("A UICanvas cannot be mounted there", status),
                    nameof(value)
                );
            ThrowIfFailed(status, "Failed to write UICanvas mount");
        }
    }
}
