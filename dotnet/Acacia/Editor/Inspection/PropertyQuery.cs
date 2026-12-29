namespace Acacia.Editor.Inspection;

/// <summary>
/// Identifies one property to read in
/// <see cref="Inspector.GetValues(IReadOnlyList{World.NodeRef}, IReadOnlyList{PropertyQuery})"/>.
/// </summary>
public readonly record struct PropertyQuery(ComponentTypeRef ComponentType, PropertyPath Path);
