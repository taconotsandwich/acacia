namespace Acacia.Engine.UI;

/// <summary>Why an action-stream read could not be served. The hierarchy is closed.</summary>
public abstract record UIActionReadError
{
    private UIActionReadError()
    {
    }

    /// <summary>Which read failure this is.</summary>
    public abstract UIActionReadErrorKind Kind { get; }

    /// <summary>The cursor was never issued by this stream.</summary>
    public sealed record InvalidCursor : UIActionReadError
    {
        /// <summary>The only invalid-cursor failure there is.</summary>
        public static InvalidCursor Instance { get; } = new();

        /// <inheritdoc />
        public override UIActionReadErrorKind Kind => UIActionReadErrorKind.InvalidCursor;
    }

    /// <summary>
    /// The cursor is older than the retained window, so actions the consumer
    /// never saw have already been dropped. Reading from
    /// <paramref name="OldestAvailable"/> resumes without silence.
    /// </summary>
    public sealed record CursorOverrun(UIActionCursor OldestAvailable, ulong OldestFrame)
        : UIActionReadError
    {
        /// <inheritdoc />
        public override UIActionReadErrorKind Kind => UIActionReadErrorKind.CursorOverrun;
    }
}
