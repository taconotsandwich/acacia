namespace Acacia.Editor;

internal sealed record EditorWindowSnapshot(
    IReadOnlyList<EditorWindowDeclaration> Registered,
    IReadOnlyDictionary<string, EditorWindowContent> Open,
    IReadOnlyList<EditorWindowClosePrompt> ClosePrompts,
    ulong DeclarationRevision = 0
);
