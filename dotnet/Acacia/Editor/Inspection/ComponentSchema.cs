namespace Acacia.Editor.Inspection;

public sealed record ComponentSchema(
    ComponentTypeRef ComponentType,
    string DisplayName,
    InspectorSchemaSource Source,
    bool AllowMultiple,
    IReadOnlyList<PropertySchema> Properties
);
