using System.Numerics;
using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Viewports;

/// <summary>The selection states a gizmo drawer runs in, and the one it is called for.</summary>
[Flags]
public enum GizmoType
{
    /// <summary>The node is selected.</summary>
    Selected = 1,

    /// <summary>The node is not selected.</summary>
    NotSelected = 2,
}

/// <summary>
/// Draws gizmos in the Viewport for every node that carries the script type
/// of the method's <see cref="GizmoTarget{T}"/> parameter, in the selection
/// states <see cref="Type"/> names. The method is static and takes
/// <c>(GizmoTarget&lt;T&gt; target, GizmoType type)</c>; several drawers may
/// draw for one script type. Drawers run in edit mode, once per rendered
/// frame.
/// </summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class DrawGizmoAttribute : Attribute
{
    public DrawGizmoAttribute(GizmoType type) => Type = type;

    /// <summary>The selection states the drawer runs in.</summary>
    public GizmoType Type { get; }
}

/// <summary>
/// A read-only view of one node's authored values, the target a gizmo drawer
/// draws for. Edit mode has no live instance of <typeparamref name="T"/>.
/// </summary>
public sealed class GizmoTarget<T>
    where T : AcaciaScript
{
    private readonly JsonElement fields;

    internal GizmoTarget(NodeRef node, Vector3 position, Quaternion rotation, Vector3 scale, JsonElement fields)
    {
        Node = node;
        Position = position;
        Rotation = rotation;
        Scale = scale;
        this.fields = fields;
    }

    /// <summary>The node the script is on.</summary>
    public NodeRef Node { get; }

    /// <summary>The node's world position.</summary>
    public Vector3 Position { get; }

    /// <summary>The node's world rotation.</summary>
    public Quaternion Rotation { get; }

    /// <summary>The node's world scale.</summary>
    public Vector3 Scale { get; }

    /// <summary>The value authored for the script field <paramref name="field"/>, by its serialized name.</summary>
    public TValue Get<TValue>(string field)
    {
        if (fields.ValueKind != JsonValueKind.Object || !fields.TryGetProperty(field, out var value))
        {
            throw new KeyNotFoundException(
                $"Node '{Node.Value}' has no authored value for field '{field}' of {typeof(T).FullName}.");
        }

        return value.Deserialize<TValue>()!;
    }
}

/// <summary>
/// Runs the gizmo drawers of one script type over the nodes the host sends,
/// collecting what each draws. Each drawer call draws into its own list, so
/// a call that throws draws nothing and the others still draw.
/// </summary>
internal static class GizmoDrawers
{
    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
    };

    [ThreadStatic]
    private static List<GizmoShape>? drawing;

    internal static void Add(GizmoShape shape) =>
        (drawing ?? throw new InvalidOperationException("EditorGizmos draws only inside a [DrawGizmo] method.")).Add(shape);

    /// <summary>Run <paramref name="request"/>'s batch with <paramref name="drawers"/> and return the result as camelCase JSON.</summary>
    internal static byte[] Draw(IReadOnlyList<GizmoDrawerEntry> drawers, byte[] request)
    {
        var batch = JsonSerializer.Deserialize<GizmoBatch>(request, JsonOptions)
            ?? throw new InvalidOperationException("The gizmo batch is empty.");
        var shapes = new List<GizmoShape>();
        var errors = new List<string>();
        foreach (var run in batch.Runs)
        {
            var drawer = drawers.FirstOrDefault(entry =>
                entry.Component == batch.Component && entry.TypeName == run.TypeName && entry.MethodName == run.Method);
            if (drawer is null)
            {
                errors.Add($"Gizmo drawer '{run.TypeName}.{run.Method}' is not loaded.");
                continue;
            }

            foreach (var index in run.Targets)
            {
                var target = index >= 0 && index < batch.Targets.Count
                    ? batch.Targets[index]
                    : throw new InvalidOperationException($"Gizmo batch target {index} does not exist.");
                var drawn = new List<GizmoShape>();
                var previous = drawing;
                drawing = drawn;
                try
                {
                    drawer.Draw(target);
                    shapes.AddRange(drawn);
                }
                catch (Exception error)
                {
                    errors.Add(
                        $"Gizmo drawer '{run.TypeName}.{run.Method}' failed on node '{target.Node}': {error.GetType().Name}: {error.Message}");
                }
                finally
                {
                    drawing = previous;
                }
            }
        }

        return JsonSerializer.SerializeToUtf8Bytes(new GizmoBatchResult(shapes, errors), JsonOptions);
    }

    internal static Action<GizmoBatchTarget> Bind<T>(Action<GizmoTarget<T>, GizmoType> draw)
        where T : AcaciaScript =>
        target => draw(
            new GizmoTarget<T>(
                new NodeRef(target.Node),
                Vector(target.Position),
                new Quaternion(target.Rotation[0], target.Rotation[1], target.Rotation[2], target.Rotation[3]),
                Vector(target.Scale),
                target.Fields),
            target.Selected ? GizmoType.Selected : GizmoType.NotSelected);

    private static Vector3 Vector(float[] value) => new(value[0], value[1], value[2]);
}

/// <summary>One declared drawer, bound to the method the generated code names.</summary>
internal sealed record GizmoDrawerEntry(
    string Component,
    string TypeName,
    string MethodName,
    GizmoType Type,
    Action<GizmoBatchTarget> Draw);

internal sealed record GizmoBatch(
    string Component,
    IReadOnlyList<GizmoBatchTarget> Targets,
    IReadOnlyList<GizmoRun> Runs);

internal sealed record GizmoBatchTarget(
    string Node,
    bool Selected,
    float[] Position,
    float[] Rotation,
    float[] Scale,
    JsonElement Fields);

internal sealed record GizmoRun(string TypeName, string Method, IReadOnlyList<int> Targets);

internal sealed record GizmoBatchResult(IReadOnlyList<GizmoShape> Shapes, IReadOnlyList<string> Errors);

/// <summary>
/// A shape in world space, tagged by <see cref="Kind"/>; <see cref="Color"/> is straight RGBA and
/// <see cref="Rotation"/> a quaternion as x, y, z, w.
/// </summary>
internal sealed record GizmoShape(
    string Kind,
    float[]? Color = null,
    float[]? From = null,
    float[]? To = null,
    float[]? Center = null,
    float[]? Size = null,
    float? Radius = null,
    float[]? Normal = null,
    float[]? Rotation = null,
    float[]? Position = null,
    float? HeadSize = null,
    float[]? FromDir = null,
    float? Angle = null,
    float? Height = null,
    IReadOnlyList<float[]>? Points = null,
    bool? Closed = null,
    float[]? Origin = null,
    float? Length = null,
    float? SizePx = null,
    string? Shape = null,
    string? Text = null,
    float[]? Direction = null,
    float[]? Tip = null)
{
    internal static float[] Of(Vector2 value) => new[] { value.X, value.Y };

    internal static float[] Of(Vector3 value) => new[] { value.X, value.Y, value.Z };

    internal static float[] Of(Quaternion value) => new[] { value.X, value.Y, value.Z, value.W };

    internal static float[] Of(Color color) => new[] { color.R, color.G, color.B, color.A };

    internal static IReadOnlyList<float[]> Of(IReadOnlyList<Vector3> points) =>
        points.Select(Of).ToArray();
}
