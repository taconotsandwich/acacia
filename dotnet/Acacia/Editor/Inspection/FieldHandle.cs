using System.Text.Json.Nodes;
using Acacia.Editor.World;

namespace Acacia.Editor.Inspection;

/// <summary>
/// The field a <see cref="FieldDrawer"/> draws, on every node the Inspector
/// shows. It reads and writes the field as its default row does, so each
/// <see cref="SetValue"/> records its own undo step and runs the component's
/// editor on each node.
/// </summary>
public sealed class FieldHandle
{
    private readonly JsonObject? _arguments;

    internal FieldHandle(
        IReadOnlyList<NodeRef> nodes,
        ComponentTypeRef component,
        PropertyPath path,
        string displayName,
        JsonObject? arguments
    )
    {
        Node = nodes[0];
        Nodes = nodes;
        Component = component;
        Path = path;
        DisplayName = displayName;
        _arguments = arguments;
    }

    /// <summary>The primary node the Inspector shows, first in <see cref="Nodes"/>.</summary>
    public NodeRef Node { get; }

    /// <summary>Every node the Inspector shows, in selection order.</summary>
    public IReadOnlyList<NodeRef> Nodes { get; }

    /// <summary>The component the field belongs to.</summary>
    public ComponentTypeRef Component { get; }

    /// <summary>The field's path in the component.</summary>
    public PropertyPath Path { get; }

    /// <summary>The label the field's default row shows.</summary>
    public string DisplayName { get; }

    /// <summary>Whether the drawn attribute set <paramref name="name"/>.</summary>
    public bool HasArgument(string name) => _arguments?.ContainsKey(name) == true;

    /// <summary>
    /// The value the drawn attribute gives <paramref name="name"/>: a
    /// constructor argument by its parameter name, a named argument by its
    /// member name.
    /// </summary>
    /// <exception cref="KeyNotFoundException">The attribute did not set it.</exception>
    public TValue Argument<TValue>(string name)
    {
        if (_arguments is null || !_arguments.TryGetPropertyValue(name, out var value))
        {
            throw new KeyNotFoundException($"The attribute drawn on '{Path}' sets no '{name}'.");
        }

        return InspectorValues.Read<TValue>(value, name);
    }

    /// <summary>The field's current value on <see cref="Node"/>.</summary>
    public PropertyValue GetValue() => Inspector.GetValue(Node, Component, Path);

    /// <summary>Whether the nodes hold different values of the field. One node never does.</summary>
    public bool HasMultipleValues()
    {
        if (Nodes.Count == 1)
        {
            return false;
        }

        return Inspector.GetValues(Nodes, [new PropertyQuery(Component, Path)]).Values[0].HasMultipleValues;
    }

    /// <summary>Set the field on every node, as one undo step.</summary>
    public void SetValue(PropertyValue value) => Inspector.SetValue(Nodes, Component, Path, value);
}
