using System.Numerics;
using System.Text.Json;
using Acacia.Editor.World;
using Acacia.Engine;

namespace Acacia.Editor.Viewports;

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
                $"Node '{Node.Value}' has no authored value for field '{field}' of {typeof(T).FullName}."
            );
        }

        return value.Deserialize<TValue>()!;
    }
}
