using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Inspection;

public sealed record InspectorPropertyState(
    PropertySchema Schema,
    PropertyValue Value,
    bool HasMultipleValues,
    bool IsOverridden
);
