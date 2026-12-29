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

    /// <summary>Whether the drawer draws its field when multiple selected nodes share it.</summary>
    public bool SupportsMultiEdit { get; init; }
}
