namespace Acacia.Editor.Diagnostics;

public sealed record ConsoleLogEntry(
    long Id,
    DateTimeOffset Timestamp,
    ulong Frame,
    ConsoleLogLevel Level,
    string Category,
    string Message,
    string Source,
    string? StackTrace
);
