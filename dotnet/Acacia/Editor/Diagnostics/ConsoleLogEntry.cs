namespace Acacia.Editor.Diagnostics;

/// <summary>An entry recorded in the editor Console.</summary>
/// <param name="Id">Monotonic sequence number within the editor session.</param>
/// <param name="Timestamp">
/// UTC wall-clock time when the entry was recorded in the editor; for game and
/// engine log entries this is the time of arrival in the editor.
/// </param>
/// <param name="Frame">Frame number recorded for the entry.</param>
/// <param name="Level">Severity level of the entry.</param>
/// <param name="Category">Log category or subsystem source.</param>
/// <param name="Message">Formatted message text.</param>
/// <param name="Source">Originating process or Play game instance name.</param>
/// <param name="StackTrace">Stack trace captured at the log origin, if any.</param>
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
