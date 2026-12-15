using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Inspection;

public sealed record PropertySchema(
    PropertyPath Path,
    string DisplayName,
    InspectorFieldKind Kind,
    string TypeName,
    InspectorSchemaSource Source,
    bool IsReadOnly,
    bool IsNullable,
    string? Group,
    string? Tooltip,
    double? Min,
    double? Max,
    IReadOnlyList<PropertyOption> Options
);
