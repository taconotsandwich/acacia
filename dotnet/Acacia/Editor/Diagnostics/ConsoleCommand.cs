namespace Acacia.Editor.Diagnostics;

public sealed record ConsoleCommand(
    string Id,
    string DisplayName,
    string Description,
    string Usage);
