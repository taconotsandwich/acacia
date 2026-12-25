using Acacia.Engine.Mathematics;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering;

/// <summary>Standalone text centered on a node's world plane, without an HTML document.</summary>
/// <remarks>
/// Requires the Rendering package and a node with a 2D or 3D transform. Uses the shared font,
/// shaping, and glyph pipeline. SortLayer and SortOrder order world text alongside
/// 2D renderers and world-space UI canvases.
/// </remarks>
public sealed partial class TextRenderer : Component
{
    internal TextRenderer(Entity entity)
    {
        Entity = entity;
    }

    /// <summary>Get an existing TextRenderer, throwing if the entity has none.</summary>
    public static TextRenderer Of(Entity entity) =>
        ComponentRegistry.TryGet<TextRenderer>(entity, out var renderer)
            ? renderer!
            : throw new InvalidOperationException("Entity does not have a TextRenderer component.");

    /// <summary>
    /// Create world text at runtime. An empty font uses the shared default font, and a null
    /// <paramref name="sortLayer"/> draws on sort layer 1, the "UI" layer of the default settings.
    /// </summary>
    public static unsafe TextRenderer Add(
        Entity entity,
        string text = "",
        AssetRef<FontAsset> font = default,
        float fontSize = 24f,
        float pixelsPerUnit = 100f,
        SortLayer? sortLayer = null,
        SortOrder sortOrder = default
    )
    {
        ArgumentNullException.ThrowIfNull(text);
        RequirePositive(fontSize, nameof(fontSize));
        RequirePositive(pixelsPerUnit, nameof(pixelsPerUnit));
        EntityGuards.EnsureAlive(entity);
        var data = new FfiTextRenderer
        {
            FontSize = fontSize,
            PixelsPerUnit = pixelsPerUnit,
            Color = Color.White,
            SortLayer = (sortLayer ?? new SortLayer(1)).Index,
            SortOrder = sortOrder.Value,
            Visible = 1,
        };
        UuidConvert.ToBigEndian(font.Id.Value, new Span<byte>(data.FontId, 16));
        data.RasterMode = (byte)GlyphRasterMode.Sdf;
        byte[] bytes = TextBytes(text);
        fixed (byte* pointer = bytes)
            ThrowIfFailed(
                NativeMethods.acacia_text_renderer_add(entity, (IntPtr)(&data), (IntPtr)pointer, bytes.Length)
            );
        return (TextRenderer)
            NativeComponentCache.GetOrCreate(entity, ManagedComponentKind.TextRenderer, () =>
                new TextRenderer(entity)
            )!;
    }

    /// <summary>Remove the native component; existing wrappers become invalid.</summary>
    public static void Remove(Entity entity)
    {
        EntityGuards.EnsureAlive(entity);
        ThrowIfFailed(NativeMethods.acacia_text_renderer_remove(entity));
        NativeComponentCache.Remove(entity, ManagedComponentKind.TextRenderer);
    }

    /// <summary>UTF-8 text. Empty text emits no glyphs and may be populated later.</summary>
    public unsafe string Text
    {
        get
        {
            int length = NativeMethods.acacia_text_renderer_text_read(Entity, IntPtr.Zero, 0);
            if (length < 0)
                throw new InvalidOperationException("TextRenderer text could not be read.");
            if (length == 0)
                return string.Empty;
            byte[] bytes = new byte[length];
            fixed (byte* pointer = bytes)
            {
                int actual = NativeMethods.acacia_text_renderer_text_read(Entity, (IntPtr)pointer, bytes.Length);
                if (actual != length)
                    throw new InvalidOperationException("TextRenderer text changed while being read.");
            }
            return RuntimeReferenceGuards.GetUtf8String(bytes);
        }
        set
        {
            byte[] bytes = TextBytes(value);
            fixed (byte* pointer = bytes)
                ThrowIfFailed(NativeMethods.acacia_text_renderer_text_set(Entity, (IntPtr)pointer, bytes.Length));
        }
    }

    /// <summary>The typed font asset, or Empty for the shared default font.</summary>
    public unsafe AssetRef<FontAsset> Font
    {
        get
        {
            var data = ReadData();
            Guid id = UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(data.FontId, 16));
            return id == Guid.Empty ? AssetRef<FontAsset>.Empty : AssetRef<FontAsset>.From(id);
        }
        set
        {
            var data = ReadData();
            UuidConvert.ToBigEndian(value.Id.Value, new Span<byte>(data.FontId, 16));
            WriteData(data);
        }
    }

    /// <summary>Font size in layout pixels, converted to world units by PixelsPerUnit.</summary>
    public float FontSize
    {
        get => ReadData().FontSize;
        set
        {
            RequirePositive(value, nameof(value));
            var data = ReadData();
            data.FontSize = value;
            WriteData(data);
        }
    }

    /// <summary>Authored sRGB color and alpha.</summary>
    public Color Color
    {
        get => ReadData().Color;
        set
        {
            var data = ReadData();
            data.Color = value;
            WriteData(data);
        }
    }

    /// <summary>The sort layer the text draws in, shared with 2D renderers and world UI canvases.</summary>
    public SortLayer SortLayer
    {
        get => new(ReadData().SortLayer);
        set
        {
            var data = ReadData();
            data.SortLayer = value.Index;
            WriteData(data);
        }
    }

    /// <summary>Where the text draws within its <see cref="SortLayer"/>: a lower order draws first.</summary>
    public SortOrder SortOrder
    {
        get => new(ReadData().SortOrder);
        set
        {
            var data = ReadData();
            data.SortOrder = value.Value;
            WriteData(data);
        }
    }

    /// <summary>Whether to emit text, without disabling the node or its scripts.</summary>
    public bool Visible
    {
        get => ReadData().Visible != 0;
        set
        {
            var data = ReadData();
            data.Visible = value ? (byte)1 : (byte)0;
            WriteData(data);
        }
    }

    /// <summary>Layout pixels per world unit. Camera zoom and DPI affect raster resolution.</summary>
    public float PixelsPerUnit
    {
        get => ReadData().PixelsPerUnit;
        set
        {
            RequirePositive(value, nameof(value));
            var data = ReadData();
            data.PixelsPerUnit = value;
            WriteData(data);
        }
    }

    /// <summary>Wrap width in world units, or zero for unbounded lines.</summary>
    public float MaxWidth
    {
        get => ReadData().MaxWidth;
        set
        {
            if (!float.IsFinite(value) || value < 0)
                throw new ArgumentOutOfRangeException(nameof(value));
            var data = ReadData();
            data.MaxWidth = value;
            WriteData(data);
        }
    }

    /// <summary>How glyphs are rasterized into the shared glyph atlas and placed on the world plane.</summary>
    public GlyphRasterMode RasterMode
    {
        get => (GlyphRasterMode)ReadData().RasterMode;
        set
        {
            if (value is not (GlyphRasterMode.Smooth or GlyphRasterMode.Sdf or GlyphRasterMode.Pixel))
                throw new ArgumentOutOfRangeException(nameof(value));
            var data = ReadData();
            data.RasterMode = (byte)value;
            WriteData(data);
        }
    }

    private unsafe FfiTextRenderer ReadData()
    {
        FfiTextRenderer data;
        ThrowIfFailed(NativeMethods.acacia_text_renderer_get(Entity, (IntPtr)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiTextRenderer data) =>
        ThrowIfFailed(NativeMethods.acacia_text_renderer_set(Entity, (IntPtr)(&data)));

    private static byte[] TextBytes(string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(text);
        if (bytes.Length > 1_048_576)
            throw new ArgumentOutOfRangeException(nameof(text), "Text exceeds 1 MiB of UTF-8.");
        return bytes;
    }

    private static void RequirePositive(float value, string name)
    {
        if (!float.IsFinite(value) || value <= 0)
            throw new ArgumentOutOfRangeException(name);
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native TextRenderer call failed", status));
    }
}
