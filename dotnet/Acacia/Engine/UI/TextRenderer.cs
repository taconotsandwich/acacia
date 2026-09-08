using Acacia.Engine.Mathematics;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

/// <summary>Standalone text centered on a node's world plane, without an HTML document.</summary>
/// <remarks>
/// Requires the UI package and a node with a 2D or 3D transform. Uses the shared font,
/// shaping, and glyph pipeline. SortingOrder orders world text and world UI canvases
/// in the world UI layer; it does not interleave with SpriteRenderer batches.
/// </remarks>
public sealed class TextRenderer : Component
{
    private static readonly System.Text.UTF8Encoding TextEncoding = new(false, true);

    internal TextRenderer(EntityRef entity) { Entity = entity; }

    /// <summary>Get an existing TextRenderer, throwing if the entity has none.</summary>
    public static TextRenderer Of(EntityRef entity) =>
        ComponentRegistry.TryGet<TextRenderer>(entity.Inner, out var renderer)
            ? renderer!
            : throw new InvalidOperationException("Entity does not have a TextRenderer component.");

    /// <summary>Create world text at runtime. An empty font uses the shared default font.</summary>
    public static unsafe TextRenderer Add(EntityRef entity, string text = "", AssetRef<FontAsset> font = default,
        float fontSize = 24f, float pixelsPerUnit = 100f)
    {
        ArgumentNullException.ThrowIfNull(text);
        RequirePositive(fontSize, nameof(fontSize));
        RequirePositive(pixelsPerUnit, nameof(pixelsPerUnit));
        EntityGuards.EnsureAlive(entity.Inner);
        var data = new FfiTextRenderer {
            FontSize = fontSize,
            PixelsPerUnit = pixelsPerUnit,
            Color = new FfiColor { R = 1, G = 1, B = 1, A = 1 },
            Visible = 1,
        };
        UuidConvert.ToBigEndian(font.Id.Value, data.FontId);
        byte[] bytes = TextBytes(text);
        fixed (byte* pointer = bytes)
            ThrowIfFailed(NativeMethods.acacia_ui_text_renderer_add(entity.Inner, (IntPtr)(&data), (IntPtr)pointer, bytes.Length));
        return (TextRenderer)NativeComponentCache.GetOrCreate(
            entity.Inner, ManagedComponentKind.TextRenderer, () => new TextRenderer(entity))!;
    }

    /// <summary>Remove the native component; existing wrappers become invalid.</summary>
    public static void Remove(EntityRef entity)
    {
        EntityGuards.EnsureAlive(entity.Inner);
        ThrowIfFailed(NativeMethods.acacia_ui_text_renderer_remove(entity.Inner));
        NativeComponentCache.Remove(entity.Inner, ManagedComponentKind.TextRenderer);
    }

    /// <summary>UTF-8 text. Empty text emits no glyphs and may be populated later.</summary>
    public unsafe string Text
    {
        get
        {
            int length = NativeMethods.acacia_ui_text_renderer_text_read(Entity.Inner, IntPtr.Zero, 0);
            if (length < 0) throw new InvalidOperationException("TextRenderer text could not be read.");
            if (length == 0) return string.Empty;
            byte[] bytes = new byte[length];
            fixed (byte* pointer = bytes)
            {
                int actual = NativeMethods.acacia_ui_text_renderer_text_read(Entity.Inner, (IntPtr)pointer, bytes.Length);
                if (actual != length) throw new InvalidOperationException("TextRenderer text changed while being read.");
            }
            return RuntimeReferenceGuards.GetUtf8String(bytes);
        }
        set
        {
            byte[] bytes = TextBytes(value);
            fixed (byte* pointer = bytes)
                ThrowIfFailed(NativeMethods.acacia_ui_text_renderer_text_set(Entity.Inner, (IntPtr)pointer, bytes.Length));
        }
    }

    /// <summary>The typed font asset, or Empty for the shared default font.</summary>
    public unsafe AssetRef<FontAsset> Font
    {
        get
        {
            var data = ReadData();
            Guid id = UuidConvert.FromBigEndian(data.FontId);
            return id == Guid.Empty ? AssetRef<FontAsset>.Empty : AssetRef<FontAsset>.From(id);
        }
        set
        {
            var data = ReadData();
            UuidConvert.ToBigEndian(value.Id.Value, data.FontId);
            WriteData(data);
        }
    }

    /// <summary>Font size in layout pixels, converted to world units by PixelsPerUnit.</summary>
    public float FontSize
    {
        get => ReadData().FontSize;
        set { RequirePositive(value, nameof(value)); var data = ReadData(); data.FontSize = value; WriteData(data); }
    }

    /// <summary>Authored sRGB color and alpha.</summary>
    public Color Color
    {
        get { var color = ReadData().Color; return new Color(color.R, color.G, color.B, color.A); }
        set { var data = ReadData(); data.Color = new FfiColor { R = value.R, G = value.G, B = value.B, A = value.A }; WriteData(data); }
    }

    /// <summary>Ordering within the world UI layer; independent of sprite sorting.</summary>
    public int SortingOrder
    {
        get => ReadData().SortingOrder;
        set { var data = ReadData(); data.SortingOrder = value; WriteData(data); }
    }

    /// <summary>Whether to emit text, without disabling the node or its scripts.</summary>
    public bool Visible
    {
        get => ReadData().Visible != 0;
        set { var data = ReadData(); data.Visible = value ? (byte)1 : (byte)0; WriteData(data); }
    }

    /// <summary>Whether this component emits text.</summary>
    public override bool Enabled { get => Visible; set => Visible = value; }

    /// <summary>Layout pixels per world unit. Camera zoom and DPI affect raster resolution.</summary>
    public float PixelsPerUnit
    {
        get => ReadData().PixelsPerUnit;
        set { RequirePositive(value, nameof(value)); var data = ReadData(); data.PixelsPerUnit = value; WriteData(data); }
    }

    /// <summary>Wrap width in world units, or zero for unbounded lines.</summary>
    public float MaxWidth
    {
        get => ReadData().MaxWidth;
        set
        {
            if (!float.IsFinite(value) || value < 0) throw new ArgumentOutOfRangeException(nameof(value));
            var data = ReadData(); data.MaxWidth = value; WriteData(data);
        }
    }

    private unsafe FfiTextRenderer ReadData()
    {
        FfiTextRenderer data;
        ThrowIfFailed(NativeMethods.acacia_ui_text_renderer_get(Entity.Inner, (IntPtr)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiTextRenderer data) =>
        ThrowIfFailed(NativeMethods.acacia_ui_text_renderer_set(Entity.Inner, (IntPtr)(&data)));

    private static byte[] TextBytes(string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        byte[] bytes = TextEncoding.GetBytes(text);
        if (bytes.Length > 1_048_576) throw new ArgumentOutOfRangeException(nameof(text), "Text exceeds 1 MiB of UTF-8.");
        return bytes;
    }

    private static void RequirePositive(float value, string name)
    {
        if (!float.IsFinite(value) || value <= 0) throw new ArgumentOutOfRangeException(name);
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native TextRenderer call failed", status));
    }
}
