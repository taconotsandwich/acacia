using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Inspection;

public sealed record ComponentSchema(
    ComponentTypeRef ComponentType,
    string DisplayName,
    InspectorSchemaSource Source,
    bool AllowMultiple,
    IReadOnlyList<PropertySchema> Properties
);
