using System.Text.Json.Nodes;
using Acacia.Editor.World;

namespace Acacia.Editor.Inspection;

/// <summary>
/// Names the <see cref="Acacia.Engine.InspectorAttribute"/> subclass a
/// <see cref="FieldDrawer"/> draws. One drawer per attribute type may be
/// declared in an assembly; across assemblies the project's wins over a
/// package's, and a package's over the engine's.
/// </summary>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
public sealed class CustomFieldDrawerAttribute(Type attributeType) : Attribute
{
    /// <summary>The attribute whose fields the drawer draws.</summary>
    public Type AttributeType { get; } = attributeType;
}

/// <summary>
/// Draws the fields that carry one inspector attribute: the GUI it builds
/// shows in place of the field's default row. A field that carries several
/// attributes with drawers is drawn by the first one written. Each drawn
/// field gets its own drawer, created when the Inspector shows the field.
/// </summary>
public abstract class FieldDrawer
{
    /// <summary>
    /// Whether the drawer draws its field while several selected nodes share
    /// it, writing each value to all of them. Without it the field shows its
    /// default row, read-only, while several nodes are selected.
    /// </summary>
    public virtual bool SupportsMultiEdit => false;

    /// <summary>
    /// Build the field's GUI on <paramref name="gui"/>. A GUI that loads no
    /// document leaves the field its default row.
    /// </summary>
    public virtual void CreateFieldGUI(EditorGui gui, FieldHandle field)
    {
    }
}

/// <summary>
/// The field a <see cref="FieldDrawer"/> draws, on every node the Inspector
/// shows. It reads and writes the field as its default row does, so each
/// <see cref="SetValue"/> records its own undo step and runs the component's
/// editor on each node.
/// </summary>
public sealed class FieldHandle
{
    private readonly JsonObject? arguments;

    internal FieldHandle(
        IReadOnlyList<NodeRef> nodes,
        ComponentTypeRef component,
        PropertyPath path,
        string displayName,
        JsonObject? arguments)
    {
        Node = nodes[0];
        Nodes = nodes;
        Component = component;
        Path = path;
        DisplayName = displayName;
        this.arguments = arguments;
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
    public bool HasArgument(string name) => arguments?.ContainsKey(name) == true;

    /// <summary>
    /// The value the drawn attribute gives <paramref name="name"/>: a
    /// constructor argument by its parameter name, a named argument by its
    /// member name.
    /// </summary>
    /// <exception cref="KeyNotFoundException">The attribute did not set it.</exception>
    public TValue Argument<TValue>(string name)
    {
        if (arguments is null || !arguments.TryGetPropertyValue(name, out var value))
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

        var first = GetValue();
        return Nodes.Skip(1).Any(node => !SameValue(first, Inspector.GetValue(node, Component, Path)));
    }

    /// <summary>Set the field on every node, as one undo step.</summary>
    public void SetValue(PropertyValue value) =>
        EditorApi.Invoke(
            EditorRoutes.INSPECTION_INSPECTOR_SET_VALUE,
            EditorApi.Arg("nodes", Nodes),
            EditorApi.Arg("componentType", Component),
            EditorApi.Arg("path", Path),
            EditorApi.Arg("value", value));

    /// <summary>
    /// Whether two values are equal, comparing the items and fields of
    /// arrays and tables by value.
    /// </summary>
    private static bool SameValue(PropertyValue a, PropertyValue b)
    {
        if (a.Items is not null || b.Items is not null)
        {
            return a with { Items = null } == b with { Items = null }
                && a.Items is not null
                && b.Items is not null
                && a.Items.Count == b.Items.Count
                && a.Items.Zip(b.Items).All(pair => SameValue(pair.First, pair.Second));
        }

        if (a.Fields is not null || b.Fields is not null)
        {
            return a with { Fields = null } == b with { Fields = null }
                && a.Fields is not null
                && b.Fields is not null
                && a.Fields.Count == b.Fields.Count
                && a.Fields.All(pair => b.Fields.TryGetValue(pair.Key, out var other) && SameValue(pair.Value, other));
        }

        return a == b;
    }
}
