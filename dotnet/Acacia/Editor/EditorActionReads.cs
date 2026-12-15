using Acacia.Engine.UI;

namespace Acacia.Editor;

/// <summary>
/// The one read every editor host makes of its canvas's action stream, matching
/// <c>unread_actions</c> in <c>crates/acacia-editor-rs/src/gui.rs</c>.
/// </summary>
internal static class EditorActionReads
{
    /// <summary>
    /// Reads the actions a host has not had yet. <paramref name="position"/> is where it
    /// stopped, or null before its first read. A batch that carries an error has no events
    /// and a next cursor at the live end, so a host that took that cursor unchecked would
    /// skip whatever the stream still held without a word. Instead a host the stream outran
    /// is told what it lost and resumes at the oldest action still held, and a cursor the
    /// stream never issued is reported before the host moves on. A host that has not read
    /// yet lost nothing, since what the stream retired was never its own, so it joins at
    /// the end.
    /// </summary>
    internal static UIActionBatch Unread(
        Func<UIActionCursor, UIActionBatch> read,
        UIActionCursor? position,
        Action<string> report
    )
    {
        var batch = read(position ?? UIActionCursor.Start);
        switch (batch.Error)
        {
            case UIActionReadError.InvalidCursor:
                report($"The action stream never issued cursor {(position ?? UIActionCursor.Start).Value}.");
                break;
            case UIActionReadError.CursorOverrun overrun when position is { } stale:
                report(
                    $"The action stream retired actions {stale.Value} to {overrun.OldestAvailable.Value} "
                        + "before they were read."
                );
                return read(overrun.OldestAvailable);
        }
        return batch;
    }
}
