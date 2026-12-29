namespace Acacia.Editor;

internal sealed record ComponentEditorEntry(
    string ComponentType,
    string EditorType,
    Func<Inspection.ComponentEditor> Create,
    bool SupportsMultiEdit = false
);
