using Acacia.Engine;
using Acacia.Engine.UI;

namespace Acacia.Editor;

internal sealed record EditorWindowSnapshot(
    IReadOnlyList<EditorWindowDeclaration> Registered,
    IReadOnlyDictionary<string, EditorWindowContent> Open,
    IReadOnlyList<EditorWindowClosePrompt> ClosePrompts
);
