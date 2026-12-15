namespace Acacia.Editor.Diagnostics;

public sealed record ConsoleCommandContext(
    string CommandLine,
    IReadOnlyList<string> Arguments);
