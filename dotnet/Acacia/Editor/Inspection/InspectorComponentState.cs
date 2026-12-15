using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Inspection;

public sealed record InspectorComponentState(
    ComponentSchema Schema,
    IReadOnlyList<InspectorPropertyState> Properties);
