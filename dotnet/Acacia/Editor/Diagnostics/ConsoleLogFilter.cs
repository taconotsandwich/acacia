namespace Acacia.Editor.Diagnostics;

public readonly record struct ConsoleLogFilter(
    ConsoleLogLevel? MinimumLevel = null,
    string? Search = null,
    string? Category = null,
    bool IncludeCollapsed = false
);
