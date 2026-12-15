namespace Acacia.Editor.Inspection;

public sealed record InspectorComponentState(ComponentSchema Schema, IReadOnlyList<InspectorPropertyState> Properties);
