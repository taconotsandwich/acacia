using System.Collections.Concurrent;

namespace Acacia.Editor;

/// <summary>
/// The synchronization context of one editor session. Work posted to it waits
/// in a queue until the session thread pumps it, so an await in editor code
/// resumes on the thread that owns the editor.
/// </summary>
internal sealed class EditorSessionContext : SynchronizationContext
{
    private readonly int _thread = Environment.CurrentManagedThreadId;
    private readonly ConcurrentQueue<(SendOrPostCallback Callback, object? State)> _ready = new();

    public override void Post(SendOrPostCallback d, object? state) => _ready.Enqueue((d, state));

    public override void Send(SendOrPostCallback d, object? state) => Run(() => d(state));

    public override SynchronizationContext CreateCopy() => this;

    public void Run(Action action)
    {
        if (Environment.CurrentManagedThreadId != _thread)
            throw new InvalidOperationException("Route continuations must run on their owning session thread");
        var previous = Current;
        SetSynchronizationContext(this);
        try
        {
            action();
        }
        finally
        {
            SetSynchronizationContext(previous);
        }
    }

    public void Pump()
    {
        // Only drain the work present at the start, with a per-tick bound.
        // A handler that repeatedly yields cannot monopolize the editor.
        var count = Math.Min(_ready.Count, 64);
        for (var index = 0; index < count && _ready.TryDequeue(out var work); index++)
            Run(() => work.Callback(work.State));
    }
}
