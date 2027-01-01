using System.Buffers;
using System.Numerics;
using System.Text.Json;
using Acacia.Engine.Gizmos;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Authoring;

/// <summary>
/// What a tool draws in the world viewport for one frame, in world space.
/// A shape draws over the frame unless it is given another <see cref="GizmoDepthMode"/>;
/// meshes are depth-tested against the 3D world.
/// </summary>
public sealed partial class ToolDrawContext
{
    private readonly ArrayBufferWriter<byte> _buffer = new();
    private readonly Utf8JsonWriter _writer;
    private readonly List<ToolHandle> _handles = new();
    private readonly HashSet<ulong> _handleIds = new();
    private readonly Matrix4x4 _viewProjection;
    private readonly Vector2 _viewSize;

    internal ToolDrawContext(Matrix4x4 viewProjection, Vector2 viewSize)
    {
        _viewProjection = viewProjection;
        _viewSize = viewSize;
        _writer = new Utf8JsonWriter(_buffer);
        _writer.WriteStartObject();
        _writer.WriteStartArray("shapes");
    }

    /// <summary>
    /// Declare an interactive handle for this frame. Two handles with the same <see cref="ToolHandle.Id"/>
    /// in one draw throw an <see cref="ArgumentException"/> naming the id.
    /// </summary>
    public void Handle(ToolHandle handle)
    {
        ArgumentNullException.ThrowIfNull(handle);
        if (!_handleIds.Add(handle.Id))
        {
            throw new ArgumentException($"Duplicate tool handle id {handle.Id} in one draw.", nameof(handle));
        }

        _handles.Add(handle);
    }

    /// <summary>A segment from <paramref name="from"/> to <paramref name="to"/>.</summary>
    public void Line(Vector3 from, Vector3 to, Color color, GizmoDepthMode depthMode = GizmoDepthMode.Overlay)
    {
        RequireFinite(from);
        RequireFinite(to);
        Begin("line");
        Write("from", from);
        Write("to", to);
        Write("color", color);
        End(depthMode);
    }

    /// <summary>The filled triangle <paramref name="a"/>, <paramref name="b"/>, <paramref name="c"/>.</summary>
    public void Triangle(
        Vector3 a,
        Vector3 b,
        Vector3 c,
        Color color,
        GizmoDepthMode depthMode = GizmoDepthMode.Overlay
    )
    {
        RequireFinite(a);
        RequireFinite(b);
        RequireFinite(c);
        Begin("triangle");
        Write("a", a);
        Write("b", b);
        Write("c", c);
        Write("color", color);
        End(depthMode);
    }

    /// <summary>The edges of the box <paramref name="size"/> across around <paramref name="center"/>.</summary>
    public void WireBox(Vector3 center, Vector3 size, Color color, GizmoDepthMode depthMode = GizmoDepthMode.Overlay)
    {
        RequireFinite(center);
        RequireFinite(size);
        Begin("wireBox");
        Write("center", center);
        Write("size", size);
        Write("color", color);
        End(depthMode);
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
        var clip = Vector4.Transform(new Vector4(at, 1f), _viewProjection);
        if (clip.W <= 0f || _viewSize.X <= 0f || !Matrix4x4.Invert(_viewProjection, out var inverse))
        {
            return 0f;
        }

        var ndc = new Vector3(clip.X, clip.Y, clip.Z) / clip.W;
        var beside = Vector4.Transform(new Vector4(ndc + new Vector3(2f / _viewSize.X, 0f, 0f), 1f), inverse);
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

    /// <summary>The shapes and handles drawn, as the JSON object the native editor reads.</summary>
    internal byte[] ToBytes()
    {
        _writer.WriteEndArray();
        _writer.WriteStartArray("handles");
        foreach (var handle in _handles)
        {
            handle.WriteTo(_writer);
        }

        _writer.WriteEndArray();
        _writer.WriteEndObject();
        _writer.Dispose();
        return _buffer.WrittenSpan.ToArray();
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
        _writer.WriteNumber("pixels", pixels);
        Write("color", color);
        _writer.WriteEndObject();
    }

    private void Begin(string kind)
    {
        _writer.WriteStartObject();
        _writer.WriteString("kind", kind);
    }

    private void End(GizmoDepthMode depthMode)
    {
        _writer.WriteString(
            "depthMode",
            depthMode switch
            {
                GizmoDepthMode.DepthTested => "depthTested",
                GizmoDepthMode.Occluded => "occluded",
                GizmoDepthMode.Overlay => "overlay",
                _ => throw new ArgumentOutOfRangeException(nameof(depthMode), depthMode, "Unknown gizmo depth mode."),
            }
        );
        _writer.WriteEndObject();
    }

    private void Write(string name, Vector3 value)
    {
        _writer.WriteStartArray(name);
        _writer.WriteNumberValue(value.X);
        _writer.WriteNumberValue(value.Y);
        _writer.WriteNumberValue(value.Z);
        _writer.WriteEndArray();
    }

    private void Write(string name, Color value)
    {
        _writer.WriteStartArray(name);
        _writer.WriteNumberValue(value.R);
        _writer.WriteNumberValue(value.G);
        _writer.WriteNumberValue(value.B);
        _writer.WriteNumberValue(value.A);
        _writer.WriteEndArray();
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
