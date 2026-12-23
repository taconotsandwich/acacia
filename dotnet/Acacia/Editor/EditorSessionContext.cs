using System.Collections.Concurrent;

namespace Acacia.Editor;

/// <summary>
/// The synchronization context of one editor session. Every editor callback
/// runs with it current, so what the callback awaits resumes on it: the
/// session thread runs the posted work at its next tick, with the bridge and
/// plugin context the work captured.
/// </summary>
internal sealed class EditorSessionContext : SynchronizationContext
{
    // A handler that repeatedly yields cannot monopolize the editor.
    private const int PumpBound = 64;

    private readonly int _thread = Environment.CurrentManagedThreadId;
    private readonly ConcurrentQueue<(SendOrPostCallback Callback, object? State)> _ready = new();

    public override void Post(SendOrPostCallback d, object? state) => _ready.Enqueue((d, state));

    public override void Send(SendOrPostCallback d, object? state) => Run(() => d(state));

    public override SynchronizationContext CreateCopy() => this;

    /// <summary>Run <paramref name="action"/> with this context current.</summary>
    public void Run(Action action)
    {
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

    /// <summary>
    /// Run the work posted before this call, at most 64 items, on the thread
    /// that made the context. Work that throws is reported and the rest still
    /// runs. Returns how many items ran.
    /// </summary>
    public int Pump()
    {
        var count = Math.Min(_ready.Count, PumpBound);
        if (count > 0)
            RequireOwnerThread();
        var ran = 0;
        while (ran < count && _ready.TryDequeue(out var work))
        {
            ran++;
            Run(() => Report(() => work.Callback(work.State)));
        }
        return ran;
    }

    private void RequireOwnerThread()
    {
        if (Environment.CurrentManagedThreadId != _thread)
            throw new InvalidOperationException("Editor continuations must run on their owning session thread");
    }

    private static void Report(Action work)
    {
        try
        {
            work();
        }
        catch (Exception error)
        {
            EditorReports.Error($"Acacia editor code failed on the session thread: {error}");
        }
    }
}
