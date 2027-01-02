namespace Acacia.Engine;

/// <summary>A change to a clock of <see cref="Time"/> was refused and changed nothing.</summary>
public sealed class ClockException : InvalidOperationException
{
    /// <summary>Why the change was refused.</summary>
    public ClockError Error { get; }

    /// <summary>The clock that was to change.</summary>
    public ClockId Clock { get; }

    internal ClockException(ClockError error, ClockId clock)
        : base(Describe(error, clock))
    {
        Error = error;
        Clock = clock;
    }

    private static string Describe(ClockError error, ClockId clock) =>
        error switch
        {
            ClockError.AlreadyExists => $"Clock '{clock}' already exists.",
            ClockError.NotFound => $"Clock '{clock}' does not exist.",
            ClockError.ImmutableClock => $"Built-in clock '{clock}' cannot be scaled or paused.",
            _ => $"Built-in clock '{clock}' cannot be removed.",
        };
}
