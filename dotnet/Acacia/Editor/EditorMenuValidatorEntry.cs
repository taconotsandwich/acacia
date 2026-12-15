namespace Acacia.Editor;

internal sealed record EditorMenuValidatorEntry(string CommandId, Func<bool> Validate);
