using System.Runtime.CompilerServices;
using Acacia.Engine;

namespace Acacia.Testing;

public sealed class EventProbe<T> : ITestEventProbe
{
    private readonly Func<(ulong Frame, ulong FixedTick)> _clock;
    private readonly Action _requireOwningThread;
    private readonly List<ObservedEvent<T>> _entries = [];
    private ulong? _lastFrame;
    private bool _disposed;

    internal EventProbe(Func<(ulong Frame, ulong FixedTick)> clock, Action requireOwningThread)
    {
        _clock = clock;
        _requireOwningThread = requireOwningThread;
    }

    public IReadOnlyList<ObservedEvent<T>> Entries
    {
        get
        {
            Capture();
            return _entries.AsReadOnly();
        }
    }
    public IReadOnlyList<T> Values
    {
        get
        {
            Capture();
            return _entries.Select(entry => entry.Value).ToArray();
        }
    }
    public int Count
    {
        get
        {
            Capture();
            return _entries.Count;
        }
    }

    public void ExpectCount(
        int expected,
        string? message = null,
        [CallerFilePath] string file = "",
        [CallerLineNumber] int line = 0
    ) => Expect.Equal(expected, Count, message, file, line);

    public void ExpectValues(
        IEnumerable<T> expected,
        string? message = null,
        [CallerFilePath] string file = "",
        [CallerLineNumber] int line = 0
    ) => Expect.SequenceEqual(expected, Values, message, file, line);

    void ITestEventProbe.Capture() => Capture();

    private void Capture()
    {
        _requireOwningThread();
        if (_disposed)
            return;
        var (frame, fixedTick) = _clock();
        if (_lastFrame == frame)
            return;
        foreach (T value in Events.Read<T>())
            _entries.Add(new ObservedEvent<T>(value, frame, fixedTick));
        _lastFrame = frame;
    }

    public void Dispose()
    {
        _requireOwningThread();
        _disposed = true;
    }
}
