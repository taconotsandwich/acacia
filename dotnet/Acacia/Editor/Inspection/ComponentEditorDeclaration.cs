namespace Acacia.Editor.Inspection;

/// <summary>
/// The <c>ComponentEditor&lt;T&gt;</c> a session uses for one component type, by descriptor key,
/// the level (<c>engine</c>, <c>package</c> or <c>project</c>) that declares it, and whether it
/// supports multi-edit.
/// </summary>
internal sealed record ComponentEditorDeclaration(
    string ComponentType,
    string EditorType,
    string Level,
    bool SupportsMultiEdit
);
