using System.Buffers;
using System.Numerics;
using System.Text.Json;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Authoring;

/// <summary>
/// What a tool draws in the world viewport for one frame, in world space.
/// Overlay shapes draw over the frame; the others and meshes are
/// depth-tested against the 3D world.
/// </summary>
public sealed partial class ToolDrawContext
{
    private readonly ArrayBufferWriter<byte> buffer = new();
    private readonly Utf8JsonWriter writer;
    private readonly Matrix4x4 viewProjection;
    private readonly Vector2 viewSize;

    internal ToolDrawContext(Matrix4x4 viewProjection, Vector2 viewSize)
    {
        this.viewProjection = viewProjection;
        this.viewSize = viewSize;
        writer = new Utf8JsonWriter(buffer);
        writer.WriteStartArray();
    }

    /// <summary>A segment from <paramref name="from"/> to <paramref name="to"/>.</summary>
    public void Line(Vector3 from, Vector3 to, Color color, bool overlay = true)
    {
        RequireFinite(from);
        RequireFinite(to);
        Begin("line");
        Write("from", from);
        Write("to", to);
        Write("color", color);
        End(overlay);
    }

    /// <summary>The filled triangle <paramref name="a"/>, <paramref name="b"/>, <paramref name="c"/>.</summary>
    public void Triangle(Vector3 a, Vector3 b, Vector3 c, Color color, bool overlay = true)
    {
        RequireFinite(a);
        RequireFinite(b);
        RequireFinite(c);
        Begin("triangle");
        Write("a", a);
        Write("b", b);
        Write("c", c);
        Write("color", color);
        End(overlay);
    }

    /// <summary>The edges of the box <paramref name="size"/> across around <paramref name="center"/>.</summary>
    public void WireBox(Vector3 center, Vector3 size, Color color, bool overlay = true)
    {
        RequireFinite(center);
        RequireFinite(size);
        Begin("wireBox");
        Write("center", center);
        Write("size", size);
        Write("color", color);
        End(overlay);
    }

    /// <summary>
    /// A square <paramref name="pixels"/> logical pixels across, centred on <paramref name="at"/>, at any distance.
    /// </summary>
    public void ScreenSquare(Vector3 at, float pixels, Color color) => Screen("screenSquare", at, pixels, color);

    /// <summary>
    /// A disc <paramref name="pixels"/> logical pixels across, centred on <paramref name="at"/>, at any distance.
    /// </summary>
    public void ScreenDisc(Vector3 at, float pixels, Color color) => Screen("screenDisc", at, pixels, color);

    /// <summary>
    /// The world length one logical pixel of the viewport covers at
    /// <paramref name="at"/>; 0 where the view does not show it.
    /// </summary>
    public float PixelsToWorld(Vector3 at)
    {
        RequireFinite(at);
        var clip = Vector4.Transform(new Vector4(at, 1f), viewProjection);
        if (clip.W <= 0f || viewSize.X <= 0f || !Matrix4x4.Invert(viewProjection, out var inverse))
        {
            return 0f;
        }

        var ndc = new Vector3(clip.X, clip.Y, clip.Z) / clip.W;
        var beside = Vector4.Transform(new Vector4(ndc + new Vector3(2f / viewSize.X, 0f, 0f), 1f), inverse);
        var distance = Vector3.Distance(new Vector3(beside.X, beside.Y, beside.Z) / beside.W, at);
        return float.IsFinite(distance) ? distance : 0f;
    }

    /// <summary>
    /// Read the native editor's view: <c>{viewProjection, size}</c>, the column-major world view-projection and the
    /// size in logical pixels.
    /// </summary>
    internal static (Matrix4x4 ViewProjection, Vector2 Size) ReadView(byte[] json)
    {
        using var document = JsonDocument.Parse(json);
        var m = Floats(document.RootElement.GetProperty("viewProjection"), 16);
        var size = Floats(document.RootElement.GetProperty("size"), 2);
        var viewProjection = new Matrix4x4(
            m[0],
            m[1],
            m[2],
            m[3],
            m[4],
            m[5],
            m[6],
            m[7],
            m[8],
            m[9],
            m[10],
            m[11],
            m[12],
            m[13],
            m[14],
            m[15]
        );
        return (viewProjection, new Vector2(size[0], size[1]));
    }

    /// <summary>The shapes drawn, as the JSON array the native editor reads.</summary>
    internal byte[] ToBytes()
    {
        writer.WriteEndArray();
        writer.Dispose();
        return buffer.WrittenSpan.ToArray();
    }

    private void Screen(string kind, Vector3 at, float pixels, Color color)
    {
        if (!float.IsFinite(pixels) || pixels < 0f)
        {
            throw new ArgumentOutOfRangeException(
                nameof(pixels),
                "Tool screen shapes need a finite, non-negative pixel size."
            );
        }

        RequireFinite(at);
        Begin(kind);
        Write("at", at);
        writer.WriteNumber("pixels", pixels);
        Write("color", color);
        writer.WriteEndObject();
    }

    private void Begin(string kind)
    {
        writer.WriteStartObject();
        writer.WriteString("kind", kind);
    }

    private void End(bool overlay)
    {
        writer.WriteBoolean("overlay", overlay);
        writer.WriteEndObject();
    }

    private void Write(string name, Vector3 value)
    {
        writer.WriteStartArray(name);
        writer.WriteNumberValue(value.X);
        writer.WriteNumberValue(value.Y);
        writer.WriteNumberValue(value.Z);
        writer.WriteEndArray();
    }

    private void Write(string name, Color value)
    {
        writer.WriteStartArray(name);
        writer.WriteNumberValue(value.R);
        writer.WriteNumberValue(value.G);
        writer.WriteNumberValue(value.B);
        writer.WriteNumberValue(value.A);
        writer.WriteEndArray();
    }

    private static void RequireFinite(Vector3 value)
    {
        if (!float.IsFinite(value.X) || !float.IsFinite(value.Y) || !float.IsFinite(value.Z))
        {
            throw new ArgumentException("Tool drawing coordinates and colors must be finite.");
        }
    }

    private static float[] Floats(JsonElement element, int count)
    {
        if (element.ValueKind != JsonValueKind.Array || element.GetArrayLength() != count)
        {
            throw new ArgumentException($"The tool view needs {count} numbers there.");
        }

        var values = new float[count];
        var index = 0;
        foreach (var item in element.EnumerateArray())
        {
            values[index++] = item.GetSingle();
        }

        return values;
    }
}
