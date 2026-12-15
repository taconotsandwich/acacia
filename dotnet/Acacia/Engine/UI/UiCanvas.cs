using System.Numerics;
using Acacia.Engine.Cameras;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
using Acacia.Engine.Cameras2D;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
using Acacia.Engine.Cameras3D;
#endif
using Acacia.Engine.Serialization;

namespace Acacia.Engine.UI;

/// <summary>
/// Render mode for a UiCanvas component. Controls how the canvas is
/// composited into the final frame.
/// </summary>
public enum RenderMode : byte
{
    ScreenSpaceOverlay = 0,
    ScreenSpaceCamera = 1,
    WorldSpace = 2,
}

public enum CanvasScaleMode : byte
{
    ConstantPixelSize = 0,
    ScaleWithScreenSize = 1,
    /// <summary>
    /// A CSS pixel is 1/96 inch on the monitor the canvas is drawn on; a
    /// monitor that reports no density keeps one CSS pixel per logical pixel.
    /// </summary>
    ConstantPhysicalSize = 2,
}

public enum CanvasScreenMatchMode : byte
{
    MatchWidthOrHeight = 0,
    Expand = 1,
    Shrink = 2,
}

/// <summary>
/// A UiCanvas component attached to an entity. Controls the render mode
/// and sort order for an in-world or screen-space UI document.
/// </summary>
public sealed partial class UiCanvas : Component
{
    private UiPresentation? _presentation;

    internal UiCanvas(EntityRef entity)
    {
        Entity = entity;
    }

    public UiPresentation Presentation => _presentation ??= new UiPresentation(Entity);

    /// <summary>
    /// Add a UiCanvas component to an entity at runtime. The document asset is
    /// identified by its UUID (as registered in the project's asset registry).
    /// Returns a <see cref="UiCanvas"/> wrapper for the newly added component.
    /// </summary>
    public static UiCanvas Add(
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
        UiWorldPlacement? worldPlacement = null)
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
            FfiUiCanvas data = default;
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
            ThrowIfFailed(
                NativeMethods.acacia_ui_canvas_add(entity.Inner, (nint)(&data)),
                "Failed to add UiCanvas");
        }
        return new UiCanvas(entity);
    }

    /// <summary>Remove the UiCanvas component from an entity.</summary>
    public static void Remove(EntityRef entity)
    {
        EntityGuards.EnsureAlive(entity.Inner);
        ThrowIfFailed(NativeMethods.acacia_ui_canvas_remove(entity.Inner), "Failed to remove UiCanvas");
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
    public void SetTargetCamera(Camera3D? camera) =>
        TargetCamera = camera is null ? null : CameraRef.From(camera);
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
    public void SetTargetCamera(Camera2D? camera) =>
        TargetCamera = camera is null ? null : CameraRef.From(camera);
#endif

    /// <summary>Node placement used by <see cref="RenderMode.WorldSpace"/>.</summary>
    public UiWorldPlacement? WorldPlacement
    {
        get
        {
            var data = ReadData();
            if (data.WorldPlacement == 0)
                return null;
            var entity = new Entity { Bits = data.WorldPlacement };
            EntityGuards.EnsureAlive(entity);
            return UiWorldPlacement.FromEntityUnchecked(new EntityRef(entity));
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
                throw new ArgumentOutOfRangeException(nameof(value), "PixelsPerUnit must be finite and greater than zero.");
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
                status => ThrowIfFailed(status, "Failed to read UiCanvas clock"));
            return name.Length == 0 ? null : name;
        }
        set
        {
            EntityGuards.EnsureAlive(Entity.Inner);
            ClockNameCodec.WriteClockName(
                value ?? string.Empty,
                allowEmpty: true,
                (ptr, len) => NativeMethods.acacia_ui_canvas_set_clock(Entity.Inner, ptr, len),
                status => ThrowIfFailed(status, "Failed to write UiCanvas clock"));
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
                status => ThrowIfFailed(status, "Failed to read UiCanvas effective clock"));
        }
    }

    private unsafe FfiUiCanvas ReadData()
    {
        EntityGuards.EnsureAlive(Entity.Inner);
        FfiUiCanvas data;
        ThrowIfFailed(
            NativeMethods.acacia_ui_canvas_get(Entity.Inner, (nint)(&data)),
            "Failed to read UiCanvas");
        ValidateData(data);
        return data;
    }

    private unsafe void WriteData(FfiUiCanvas data)
    {
        EntityGuards.EnsureAlive(Entity.Inner);
        ValidateData(data);
        ThrowIfFailed(
            NativeMethods.acacia_ui_canvas_set(Entity.Inner, (nint)(&data)),
            "Failed to write UiCanvas");
    }

    private static void ValidateData(FfiUiCanvas data)
    {
        var mode = (RenderMode)data.RenderMode;
        EnumGuards.ThrowIfUndefined(mode, nameof(FfiUiCanvas.RenderMode));
        var scaleMode = (CanvasScaleMode)data.ScaleMode;
        EnumGuards.ThrowIfUndefined(scaleMode, nameof(FfiUiCanvas.ScaleMode));
        var screenMatchMode = (CanvasScreenMatchMode)data.ScreenMatchMode;
        EnumGuards.ThrowIfUndefined(screenMatchMode, nameof(FfiUiCanvas.ScreenMatchMode));
        RequireScreenSpaceCameraTarget(mode, data.TargetCamera);
        RequireWorldSpacePlacement(mode, data.WorldPlacement);
        unsafe
        {
            if (UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(data.DocumentId, 16)) == Guid.Empty)
                throw new InvalidOperationException("UiCanvas document id must not be empty.");
        }
        if (!float.IsFinite(data.ReferenceResolutionX) ||
            !float.IsFinite(data.ReferenceResolutionY) ||
            data.ReferenceResolutionX <= 0f ||
            data.ReferenceResolutionY <= 0f)
        {
            throw new InvalidOperationException("UiCanvas reference resolution must be finite and greater than zero.");
        }
        if (!float.IsFinite(data.MatchWidthOrHeight) || data.MatchWidthOrHeight < 0f || data.MatchWidthOrHeight > 1f)
            throw new InvalidOperationException("UiCanvas match width or height must be finite and between zero and one.");
        if (!float.IsFinite(data.PixelsPerUnit) || data.PixelsPerUnit <= 0f)
            throw new InvalidOperationException("UiCanvas pixels-per-unit must be finite and greater than zero.");
        if (!float.IsFinite(data.WorldSizeX) ||
            !float.IsFinite(data.WorldSizeY) ||
            data.WorldSizeX <= 0f ||
            data.WorldSizeY <= 0f)
        {
            throw new InvalidOperationException("UiCanvas world size must be finite and greater than zero.");
        }
        _ = ReadBoolByte(data.DepthTest, nameof(FfiUiCanvas.DepthTest));
        _ = ReadBoolByte(data.FaceCamera, nameof(FfiUiCanvas.FaceCamera));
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
            throw new ArgumentOutOfRangeException(paramName, "MatchWidthOrHeight must be finite and between zero and one.");
    }

    private static void RequireScreenSpaceCameraTarget(RenderMode mode, CameraRef? targetCamera)
    {
        if (mode == RenderMode.ScreenSpaceCamera && !targetCamera.HasValue)
            throw new InvalidOperationException("ScreenSpaceCamera UiCanvas requires a target camera.");
    }

    private static void RequireScreenSpaceCameraTarget(RenderMode mode, ulong targetCamera)
    {
        if (mode == RenderMode.ScreenSpaceCamera && targetCamera == 0)
            throw new InvalidOperationException("ScreenSpaceCamera UiCanvas requires a target camera.");
    }

    private static void RequireWorldSpacePlacement(RenderMode mode, UiWorldPlacement? worldPlacement)
    {
        if (mode == RenderMode.WorldSpace && !worldPlacement.HasValue)
            throw new InvalidOperationException("WorldSpace UiCanvas requires world placement.");
    }

    private static void RequireWorldSpacePlacement(RenderMode mode, ulong worldPlacement)
    {
        if (mode == RenderMode.WorldSpace && worldPlacement == 0)
            throw new InvalidOperationException("WorldSpace UiCanvas requires world placement.");
    }
}
