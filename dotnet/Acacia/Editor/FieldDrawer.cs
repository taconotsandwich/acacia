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
    /// Build the field's GUI on <paramref name="gui"/>. A GUI that loads no
    /// document leaves the field its default row.
    /// </summary>
    public virtual void CreateFieldGUI(EditorGui gui, FieldHandle field)
    {
    }
}

/// <summary>
/// The field a <see cref="FieldDrawer"/> draws. It reads and writes the field
/// as its default row does, so each <see cref="SetValue"/> records its own
/// undo step and runs the component's editor.
/// </summary>
public sealed class FieldHandle
{
    private readonly JsonObject? arguments;

    internal FieldHandle(
        NodeRef node,
        ComponentTypeRef component,
        PropertyPath path,
        string displayName,
        JsonObject? arguments)
    {
        Node = node;
        Component = component;
        Path = path;
        DisplayName = displayName;
        this.arguments = arguments;
    }

    /// <summary>The node the Inspector shows.</summary>
    public NodeRef Node { get; }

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

    /// <summary>The field's current value.</summary>
    public PropertyValue GetValue() => Inspector.GetValue(Node, Component, Path);

    /// <summary>Set the field, as one undo step.</summary>
    public void SetValue(PropertyValue value) => Inspector.SetValue(Node, Component, Path, value);
}
