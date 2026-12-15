using Acacia.Editor.World;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Inspection;

public sealed record InspectorContext(
    IReadOnlyList<NodeRef> Nodes,
    IReadOnlyList<InspectorComponentState> Components);
