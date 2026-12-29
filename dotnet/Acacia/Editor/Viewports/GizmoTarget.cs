using System.Numerics;
using System.Reflection;
using System.Text.Json;
using System.Text.Json.Nodes;
using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;

namespace Acacia.Editor.Viewports;

/// <summary>
/// Read-only authored field and world-pose view for descriptor-targeted gizmo drawers.
/// Edit mode has no live component instance.
/// </summary>
public sealed class GizmoTarget
{
    private readonly JsonObject? _values;
    private readonly Assembly? _consumer;

    internal GizmoTarget(
        NodeRef node,
        Vector3 position,
        Quaternion rotation,
        Vector3 scale,
        JsonElement fields,
        Assembly? consumer = null
    )
    {
        Node = node;
        Position = position;
        Rotation = rotation;
        Scale = scale;
        _values = ParseFields(fields);
        _consumer = consumer;
    }

    /// <summary>The node carrying the component.</summary>
    public NodeRef Node { get; }

    /// <summary>World-space position of <see cref="Node"/>.</summary>
    public Vector3 Position { get; }

    /// <summary>World-space rotation of <see cref="Node"/>.</summary>
    public Quaternion Rotation { get; }

    /// <summary>World-space scale of <see cref="Node"/>.</summary>
    public Vector3 Scale { get; }

    /// <summary>
    /// Reads <paramref name="field"/> using the editor's authored value codec
    /// (<see cref="NodeRef"/> for node/component references).
    /// </summary>
    public TValue Get<TValue>(string field)
    {
        var path = FieldPath.Parse(field);
        if (_values is null || !path.TryFind(_values, out JsonNode? value))
        {
            throw new KeyNotFoundException($"Node '{Node.Value}' has no authored value for field '{field}'.");
        }

        return InspectorValues.Read<TValue>(value, path.Text, _consumer);
    }

    internal static JsonObject? ParseFields(JsonElement fields) =>
        fields.ValueKind == JsonValueKind.Object ? JsonNode.Parse(fields.GetRawText()) as JsonObject : null;
}

/// <summary>
/// A read-only view of one node's authored values, the target a gizmo drawer
/// draws for. Edit mode has no live instance of <typeparamref name="T"/>.
/// </summary>
public sealed class GizmoTarget<T>
    where T : AcaciaScript
{
    private readonly JsonObject? _values;

    internal GizmoTarget(NodeRef node, Vector3 position, Quaternion rotation, Vector3 scale, JsonElement fields)
    {
        Node = node;
        Position = position;
        Rotation = rotation;
        Scale = scale;
        _values = GizmoTarget.ParseFields(fields);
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
        var path = FieldPath.Parse(field);
        if (_values is null || !path.TryFind(_values, out JsonNode? value))
        {
            throw new KeyNotFoundException(
                $"Node '{Node.Value}' has no authored value for field '{field}' of {typeof(T).FullName}."
            );
        }

        return InspectorValues.Read<TValue>(value, path.Text, typeof(T).Assembly);
    }
}
