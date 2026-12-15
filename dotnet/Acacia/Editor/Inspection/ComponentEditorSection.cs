using Acacia.Editor.World;
using Acacia.Engine.UI;

namespace Acacia.Editor.Inspection;

/// <summary>
/// A section of the Inspector, on the nodes it shows in selection order,
/// <paramref name="Node"/> first: for a component type with an editor, or,
/// with <paramref name="Field"/>, for one field of the component a drawer
/// draws.
/// </summary>
internal sealed record ComponentEditorSection(
    string Id,
    string Node,
    IReadOnlyList<string> Nodes,
    string ComponentType,
    DrawnField? Field = null
)
{
    public bool Equals(ComponentEditorSection? other) =>
        other is not null
        && Id == other.Id
        && Node == other.Node
        && Nodes.SequenceEqual(other.Nodes, StringComparer.Ordinal)
        && ComponentType == other.ComponentType
        && Equals(Field, other.Field);

    public override int GetHashCode() => HashCode.Combine(Id, Node, ComponentType, Field);
}
