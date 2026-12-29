using System.Linq.Expressions;
using System.Numerics;
using System.Text.Json.Nodes;
using Acacia.Editor.World;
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
/// <see cref="Quaternion"/>, <see cref="Color"/>, <see cref="AssetRef{TAsset}"/>,
/// <see cref="AssetId"/>, <see cref="NodeRef"/>, arrays, <see cref="List{T}"/>
/// and <c>[Serializable]</c> structs or classes can be read and set.
/// </summary>
public sealed class InspectorTarget<T>
    where T : AcaciaScript
{
    private readonly JsonObject _values;
    private readonly List<ComponentFieldEdit> _edits = new();

    internal InspectorTarget(JsonObject values) => _values = values;

    internal bool ReadOnly { get; set; }

    /// <summary>The path of <paramref name="field"/>, as a hook's <c>changed</c> names it.</summary>
    public PropertyPath Path<TValue>(Expression<Func<T, TValue>> field) => new(FieldPath.Of(field).Text);

    public TValue Get<TValue>(Expression<Func<T, TValue>> field)
    {
        var path = FieldPath.Of(field);
        return InspectorValues.Read<TValue>(path.Find(_values), path.Text, typeof(T).Assembly);
    }

    /// <summary>
    /// Set <paramref name="field"/>; not allowed in <c>Validate</c>, except in
    /// its fix, nor in <c>GetFrameBounds</c>.
    /// </summary>
    public void Set<TValue>(Expression<Func<T, TValue>> field, TValue value)
    {
        EnsureWritable();
        var path = FieldPath.Of(field);
        var (node, text, structured) = InspectorValues.WriteValue(value, path.Text, typeof(T).Assembly);
        path.Replace(_values, node);
        RecordEdit(path.Text, node, text, structured);
    }

    /// <summary>
    /// Reads an authored <see cref="Node"/> or <see cref="Component"/> reference field as a <see cref="NodeRef"/>.
    /// </summary>
    public NodeRef GetNode<TRef>(Expression<Func<T, TRef?>> field)
        where TRef : class
    {
        var path = FieldPath.Of(field);
        return InspectorValues.Read<NodeRef>(path.Find(_values), path.Text, typeof(T).Assembly);
    }

    /// <summary>
    /// Sets an authored <see cref="Node"/> or <see cref="Component"/> reference field from a <see cref="NodeRef"/>.
    /// </summary>
    public void SetNode<TRef>(Expression<Func<T, TRef?>> field, NodeRef value)
        where TRef : class
    {
        EnsureWritable();
        var path = FieldPath.Of(field);
        var (node, text, structured) = InspectorValues.WriteValue(value, path.Text, typeof(T).Assembly);
        path.Replace(_values, node);
        RecordEdit(path.Text, node, text, structured);
    }

    private void EnsureWritable()
    {
        if (ReadOnly)
        {
            throw new InvalidOperationException(
                "Validate and GetFrameBounds may not set fields; Validate may return "
                    + "ValidationResult.Refuse with a fix that sets them."
            );
        }
    }

    private void RecordEdit(string path, JsonNode? node, string text, bool structured)
    {
        _edits.RemoveAll(edit => edit.Path == path);
        _edits.Add(
            structured
                ? ComponentFieldEdit.Structured(path, node?.ToJsonString() ?? "null")
                : new ComponentFieldEdit(path, text)
        );
    }

    internal ComponentEditorReply Reply(ComponentEditorRefusal? refusal, Aabb3D? frameBounds = null) =>
        new(_edits.ToArray(), refusal, frameBounds);
}
