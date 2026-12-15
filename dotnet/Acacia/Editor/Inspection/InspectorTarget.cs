using System.Linq.Expressions;
using System.Numerics;
using System.Text.Json;
using System.Text.Json.Nodes;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Inspection;

/// <summary>
/// The serialized fields of the component a <see cref="ComponentEditor{T}"/>
/// edits, named on <typeparamref name="T"/> (<c>Get(s =&gt; s.Range)</c>,
/// <c>Set(s =&gt; s.Points[0], value)</c>) so the script is never constructed.
/// It holds the values the command being edited leaves the component with.
/// Fields of type bool, an integer, float, double, string, an enum,
/// <see cref="Vector2"/>, <see cref="Vector3"/>, <see cref="Vector4"/>,
/// <see cref="Quaternion"/> or <see cref="Color"/> can be read and set.
/// </summary>
public sealed class InspectorTarget<T>
    where T : AcaciaScript
{
    private readonly JsonObject values;
    private readonly List<ComponentFieldEdit> edits = new();

    internal InspectorTarget(JsonObject values) => this.values = values;

    internal bool ReadOnly { get; set; }

    /// <summary>The path of <paramref name="field"/>, as a hook's <c>changed</c> names it.</summary>
    public PropertyPath Path<TValue>(Expression<Func<T, TValue>> field) => new(FieldPath.Of(field).Text);

    public TValue Get<TValue>(Expression<Func<T, TValue>> field)
    {
        var path = FieldPath.Of(field);
        return InspectorValues.Read<TValue>(path.Find(values), path.Text);
    }

    /// <summary>
    /// Set <paramref name="field"/>; not allowed in <c>Validate</c>, except in
    /// its fix, nor in <c>GetFrameBounds</c>.
    /// </summary>
    public void Set<TValue>(Expression<Func<T, TValue>> field, TValue value)
    {
        if (ReadOnly)
        {
            throw new InvalidOperationException(
                "Validate and GetFrameBounds may not set fields; Validate may return "
                    + "ValidationResult.Refuse with a fix that sets them."
            );
        }

        var path = FieldPath.Of(field);
        var (node, text) = InspectorValues.Write(value, path.Text);
        path.Replace(values, node);
        edits.RemoveAll(edit => edit.Path == path.Text);
        edits.Add(new ComponentFieldEdit(path.Text, text));
    }

    internal ComponentEditorReply Reply(ComponentEditorRefusal? refusal, Aabb3D? frameBounds = null) =>
        new(edits.ToArray(), refusal, frameBounds);
}
