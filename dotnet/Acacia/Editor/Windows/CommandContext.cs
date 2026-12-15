namespace Acacia.Editor.Windows;

public sealed record CommandContext(
    string CommandId,
    IReadOnlyDictionary<string, string> Arguments);
