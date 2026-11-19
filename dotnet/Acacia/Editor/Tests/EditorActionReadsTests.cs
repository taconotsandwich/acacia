using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Editor.Tests;

/// <summary>
/// The window, inspector, settings page and overlay hosts all read their canvas's actions
/// through <see cref="EditorActionReads"/>. A stream that cannot serve a read answers with
/// an error, no events, and a next cursor at its live end; these feed it that answer.
/// </summary>
public sealed class EditorActionReadsTests
{
    private static readonly UiActionCursor LiveEnd = new(40);

    [Fact]
    public void AnOutrunReaderIsToldWhatItLostAndResumesAtTheOldestHeldAction()
    {
        var stream = new Stream(oldest: new UiActionCursor(30));
        var reports = new List<string>();

        var batch = EditorActionReads.Unread(stream.Read, new UiActionCursor(12), reports.Add);

        Assert.Equal([new UiActionCursor(12), new UiActionCursor(30)], stream.Reads);
        Assert.Null(batch.Error);
        Assert.Equal(new UiActionCursor(30), batch.FirstCursor);
        Assert.Single(batch.Events);
        Assert.Equal(LiveEnd, batch.NextCursor);
        Assert.Equal(["The action stream retired actions 12 to 30 before they were read."], reports);
    }

    [Fact]
    public void ACursorTheStreamNeverIssuedIsReportedBeforeTheReaderMovesOn()
    {
        var stream = new Stream(oldest: new UiActionCursor(30));
        var reports = new List<string>();

        var batch = EditorActionReads.Unread(stream.Read, new UiActionCursor(99), reports.Add);

        Assert.Equal([new UiActionCursor(99)], stream.Reads);
        Assert.IsType<UiActionReadError.InvalidCursor>(batch.Error);
        Assert.Empty(batch.Events);
        Assert.Equal(LiveEnd, batch.NextCursor);
        Assert.Equal(["The action stream never issued cursor 99."], reports);
    }

    [Fact]
    public void AReaderThatHasNotReadYetJoinsAtTheEndWithoutAReport()
    {
        var stream = new Stream(oldest: new UiActionCursor(30));
        var reports = new List<string>();

        var batch = EditorActionReads.Unread(stream.Read, null, reports.Add);

        Assert.Equal([UiActionCursor.Start], stream.Reads);
        Assert.Empty(batch.Events);
        Assert.Equal(LiveEnd, batch.NextCursor);
        Assert.Empty(reports);
    }

    [Fact]
    public void AReadTheStreamCanServeIsHandedOverUntouched()
    {
        var stream = new Stream(oldest: new UiActionCursor(30));
        var reports = new List<string>();

        var batch = EditorActionReads.Unread(stream.Read, new UiActionCursor(35), reports.Add);

        Assert.Equal([new UiActionCursor(35)], stream.Reads);
        Assert.Null(batch.Error);
        Assert.Single(batch.Events);
        Assert.Empty(reports);
    }

    /// <summary>
    /// Holds the actions from <paramref name="oldest"/> up to <see cref="LiveEnd"/> and
    /// refuses a read the way the native stream does. A read it can serve answers with
    /// the action at the cursor.
    /// </summary>
    private sealed class Stream(UiActionCursor oldest)
    {
        public List<UiActionCursor> Reads { get; } = [];

        public UiActionBatch Read(UiActionCursor cursor)
        {
            Reads.Add(cursor);
            if (cursor.Value > LiveEnd.Value)
                return Refused(cursor, UiActionReadError.InvalidCursor.Instance);
            if (cursor.Value < oldest.Value)
                return Refused(cursor, new UiActionReadError.CursorOverrun(oldest, OldestFrame: 3));
            return new UiActionBatch(cursor, LiveEnd, null, [Action(cursor.Value)]);
        }

        private static UiActionBatch Refused(UiActionCursor cursor, UiActionReadError error) =>
            new(cursor, LiveEnd, error, []);

        private static UiActionEvent Action(ulong sequence) => new(
            Frame: 3,
            Sequence: sequence,
            Window: 0,
            Source: UiElementId.None,
            Event: default,
            Phase: UiEventPhase.End,
            Modifiers: default,
            Payload: new UiActionPayload.None(),
            AuthoredId: "",
            CollectionView: null,
            CollectionKey: null);
    }
}
