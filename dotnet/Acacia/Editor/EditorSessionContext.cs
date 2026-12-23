using System.Collections.Concurrent;

namespace Acacia.Editor;

/// <summary>
/// The synchronization context of one editor session. Every editor callback
/// runs with it current, so what the callback awaits resumes on it: the
/// session thread runs the posted work at its next tick, with the bridge and
/// plugin context the work captured. Each tick also runs the calls the code
/// delayed to it and the update handlers the code added. The session's code
/// unloads only once none of the posted work is pending.
/// </summary>
internal sealed class EditorSessionContext : SynchronizationContext
{
    // A handler that repeatedly yields cannot monopolize the editor.
    private const int PumpBound = 64;

    private readonly int _thread = Environment.CurrentManagedThreadId;
    private readonly ConcurrentQueue<(SendOrPostCallback Callback, object? State)> _ready = new();
    private readonly List<Task> _tracked = new();
    private readonly List<Action> _updates = new();
    private List<Action> _delayed = new();
    private CancellationTokenSource _stopping = new();
    private int _operations;

    /// <summary>
    /// Cancelled when the session tries to stop, so the work its code started
    /// can end before the code unloads.
    /// </summary>
    public CancellationToken Stopping => _stopping.Token;

    public override void Post(SendOrPostCallback d, object? state) => _ready.Enqueue((d, state));

    public override void Send(SendOrPostCallback d, object? state) => Run(() => d(state));

    public override SynchronizationContext CreateCopy() => this;

    // An async void method that starts under this context is pending until it returns.
    public override void OperationStarted() => Interlocked.Increment(ref _operations);

    public override void OperationCompleted() => Interlocked.Decrement(ref _operations);

    /// <summary>Keep the code loaded until <paramref name="task"/> ends, even once nothing waits for it.</summary>
    public void Track(Task task)
    {
        _tracked.RemoveAll(tracked => tracked.IsCompleted);
        _tracked.Add(task);
    }

    /// <summary>Run <paramref name="handler"/> at every tick from the next one on.</summary>
    public void AddUpdate(Action handler) => _updates.Add(handler);

    /// <summary>Stop running the latest added <paramref name="handler"/> equal to this one.</summary>
    public void RemoveUpdate(Action handler)
    {
        var index = _updates.LastIndexOf(handler);
        if (index >= 0)
            _updates.RemoveAt(index);
    }

    /// <summary>Run <paramref name="callback"/> once, at the next tick.</summary>
    public void Delay(Action callback) => _delayed.Add(callback);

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
    /// One editor tick: the calls delayed before it, then the update
    /// handlers in the order they were added, then the posted work (see
    /// <see cref="Pump"/>). Returns how many items ran.
    /// </summary>
    public int Tick()
    {
        if (_delayed.Count > 0 || _updates.Count > 0)
            RequireOwnerThread();
        var delayed = _delayed;
        _delayed = new();
        foreach (var callback in delayed)
            Run(() => Report(callback));
        var updates = _updates.ToArray();
        foreach (var handler in updates)
            Run(() => Report(handler));
        return delayed.Count + updates.Length + Pump();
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

    /// <summary>
    /// Cancel <see cref="Stopping"/> and run what that resumed. True once no
    /// work is posted, running or tracked, so the code can unload. Otherwise
    /// the session runs on as it was, with a new <see cref="Stopping"/> for
    /// the work it starts before the next try.
    /// </summary>
    public bool TryStop()
    {
        Run(() => Report(_stopping.Cancel));
        Pump();
        _tracked.RemoveAll(task => task.IsCompleted);
        if (_ready.IsEmpty && Volatile.Read(ref _operations) == 0 && _tracked.Count == 0)
            return true;
        _stopping = new CancellationTokenSource();
        return false;
    }

    /// <summary>
    /// Drop the work left, the delayed calls and the update handlers, so none
    /// runs once the code is going and none keeps it loaded.
    /// </summary>
    public void Close()
    {
        _ready.Clear();
        _tracked.Clear();
        _updates.Clear();
        _delayed.Clear();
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
