namespace Acacia.Editor.Inspection;

/// <summary>
/// One property assignment in
/// <see
/// cref="Inspector.SetValues(IReadOnlyList{World.NodeRef}, IReadOnlyList{PropertyWrite}, EditorRevision?, string?)"/>.
/// </summary>
public readonly record struct PropertyWrite(ComponentTypeRef ComponentType, PropertyPath Path, PropertyValue Value);
