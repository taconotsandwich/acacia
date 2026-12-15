using Acacia.Editor.World;

namespace Acacia.Editor.Inspection;

public sealed record InspectorContext(IReadOnlyList<NodeRef> Nodes, IReadOnlyList<InspectorComponentState> Components);
