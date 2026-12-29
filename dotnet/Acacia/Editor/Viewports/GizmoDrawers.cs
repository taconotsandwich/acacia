using System.Numerics;
using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.World;
using Acacia.Engine;

namespace Acacia.Editor.Viewports;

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
    private static List<GizmoShape>? _drawing;

    /// <summary>
    /// Add <paramref name="shape"/> to the drawer call that is running. A shape with a number
    /// that is not finite throws here, so it fails only the call that drew it.
    /// </summary>
    internal static void Add(GizmoShape shape)
    {
        if (!shape.IsFinite())
        {
            throw new ArgumentException("Gizmo geometry and colors must be finite.");
        }

        (_drawing ?? throw new InvalidOperationException("EditorGizmos draws only inside a [DrawGizmo] method.")).Add(
            shape
        );
    }

    /// <summary>
    /// Run <paramref name="request"/>'s batch with <paramref name="drawers"/> and return the result as camelCase JSON.
    /// </summary>
    internal static byte[] Draw(IReadOnlyList<GizmoDrawerEntry> drawers, byte[] request)
    {
        var batch = JsonSerializer.Deserialize<GizmoBatch>(request, JsonOptions)
            ?? throw new InvalidOperationException("The gizmo batch is empty.");
        var shapes = new List<GizmoShape>();
        var errors = new List<string>();
        foreach (var run in batch.Runs)
        {
            var drawer = drawers.FirstOrDefault(entry =>
                entry.Component == batch.Component && entry.TypeName == run.TypeName && entry.MethodName == run.Method
            );
            if (drawer is null)
            {
                errors.Add($"Gizmo drawer '{run.TypeName}.{run.Method}' is not loaded.");
                continue;
            }

            foreach (var index in run.Targets)
            {
                var target =
                    index >= 0 && index < batch.Targets.Count
                        ? batch.Targets[index]
                        : throw new InvalidOperationException($"Gizmo batch target {index} does not exist.");
                var drawn = new List<GizmoShape>();
                var previous = _drawing;
                _drawing = drawn;
                try
                {
                    drawer.Draw(target);
                    shapes.AddRange(drawn);
                }
                catch (Exception error)
                {
                    errors.Add(
                        $"Gizmo drawer '{run.TypeName}.{run.Method}' failed on node '{target.Node}': "
                            + $"{error.GetType().Name}: {error.Message}"
                    );
                }
                finally
                {
                    _drawing = previous;
                }
            }
        }

        return JsonSerializer.SerializeToUtf8Bytes(new GizmoBatchResult(shapes, errors), JsonOptions);
    }

    internal static Action<GizmoBatchTarget> Bind(Action<GizmoTarget, GizmoType> draw) =>
        target =>
            draw(
                new GizmoTarget(
                    new NodeRef(target.Node),
                    Vector(target.Position),
                    new Quaternion(target.Rotation[0], target.Rotation[1], target.Rotation[2], target.Rotation[3]),
                    Vector(target.Scale),
                    target.Fields,
                    draw.Method.DeclaringType?.Assembly
                ),
                target.Selected ? GizmoType.Selected : GizmoType.NotSelected
            );

    internal static Action<GizmoBatchTarget> Bind<T>(Action<GizmoTarget<T>, GizmoType> draw)
        where T : AcaciaScript =>
        target =>
            draw(
                new GizmoTarget<T>(
                    new NodeRef(target.Node),
                    Vector(target.Position),
                    new Quaternion(target.Rotation[0], target.Rotation[1], target.Rotation[2], target.Rotation[3]),
                    Vector(target.Scale),
                    target.Fields
                ),
                target.Selected ? GizmoType.Selected : GizmoType.NotSelected
            );

    private static Vector3 Vector(float[] value) => new(value[0], value[1], value[2]);
}
