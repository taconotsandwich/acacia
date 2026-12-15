namespace Acacia.Editor.Inspection;

public sealed record InspectorPropertyState(
    PropertySchema Schema,
    PropertyValue Value,
    bool HasMultipleValues,
    bool IsOverridden
);
