using Acacia.Editor.World;

namespace Acacia.Editor.Inspection;

/// <summary>Inspected component and script state of one or more nodes at <paramref name="Revision"/>.</summary>
public sealed record InspectorContext(
    IReadOnlyList<NodeRef> Nodes,
    IReadOnlyList<InspectorComponentState> Components,
    EditorRevision Revision
);
