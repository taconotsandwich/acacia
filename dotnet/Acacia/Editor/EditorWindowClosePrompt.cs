namespace Acacia.Editor;

internal sealed record EditorWindowClosePrompt(string Id, ulong Instance, ulong Request, string Title, string Message);
