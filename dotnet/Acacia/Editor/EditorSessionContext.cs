using System.Collections.Concurrent;
using System.Diagnostics;

namespace Acacia.Editor;

/// <summary>
/// The synchronization context of one editor session. Every editor callback
/// runs with it current, so what the callback awaits resumes on it: the
/// session thread runs the posted work at its next tick, with the bridge and
/// plugin context the work captured. Each tick also runs the calls the code
/// delayed to it and the update handlers the code added. A host that ticks
/// only while there is work is told of each of these as it is queued. When
/// the code is to unload, <see cref="Stop"/> cancels <see cref="Stopping"/>
/// and gives the work a grace period to end; <see cref="Close"/> then drops
/// what is left.
/// </summary>
internal sealed class EditorSessionContext : SynchronizationContext
{
    // A handler that repeatedly yields cannot monopolize the editor.
    private const int PumpBound = 64;

    // How long a stopping session sleeps when none of its work is ready.
    private static readonly TimeSpan SettlePoll = TimeSpan.FromMilliseconds(10);

    // The editor callback running now, which flows into what it awaits.
    private static readonly AsyncLocal<string?> CallbackName = new();

    private readonly int _thread = Environment.CurrentManagedThreadId;
    private readonly ConcurrentQueue<(SendOrPostCallback Callback, object? State)> _ready = new();
    private readonly List<(Task Task, string Name)> _tracked = new();
    private readonly List<(Action Handler, string Name)> _updates = new();
    private List<(Action Callback, string Name)> _delayed = new();
    private readonly CancellationTokenSource _stopping = new();
    private readonly Dictionary<string, int> _operations = new(StringComparer.Ordinal);
    private int _pendingOperations;
    private volatile bool _closed;

    // The host's call for a tick and the session thread it names; null when
    // the host ticks without being asked.
    private readonly unsafe delegate* unmanaged[Cdecl]<ulong, void> _wake;
    private readonly ulong _session;

    public EditorSessionContext() { }

    /// <summary>
    /// A context that calls <paramref name="wake"/> with
    /// <paramref name="session"/> each time work is queued for the next tick.
    /// </summary>
    public unsafe EditorSessionContext(delegate* unmanaged[Cdecl]<ulong, void> wake, ulong session)
    {
        _wake = wake;
        _session = session;
    }

    /// <summary>Cancelled when the session's code begins to unload, so the work it started can end first.</summary>
    public CancellationToken Stopping => _stopping.Token;

    /// <summary>
    /// Name the editor callback that runs until the scope ends, so the work it
    /// leaves pending can be named if it is cut off.
    /// </summary>
    public static CallbackScope Running(string callback)
    {
        var scope = new CallbackScope(CallbackName.Value);
        CallbackName.Value = callback;
        return scope;
    }

    /// <summary>The method <paramref name="callback"/> runs, by type and name.</summary>
    public static string Name(Delegate callback) => $"{callback.Method.DeclaringType?.FullName}.{callback.Method.Name}";

    // Work posted once the code is gone is dropped, so none of it runs and
    // none keeps the code loaded.
    public override void Post(SendOrPostCallback d, object? state)
    {
        if (_closed)
            return;
        _ready.Enqueue((d, state));
        if (_closed)
            _ready.Clear();
        else
            Wake();
    }

    public override void Send(SendOrPostCallback d, object? state)
    {
        if (!_closed)
            Run(() => d(state));
    }

    public override SynchronizationContext CreateCopy() => this;

    // An async void method that starts under this context is pending until
    // it returns, under the name of the callback that started it.
    public override void OperationStarted()
    {
        var callback = RunningCallback;
        lock (_operations)
        {
            _pendingOperations++;
            _operations[callback] = _operations.GetValueOrDefault(callback) + 1;
        }
    }

    public override void OperationCompleted()
    {
        var callback = RunningCallback;
        lock (_operations)
        {
            _pendingOperations--;
            if (_operations.TryGetValue(callback, out var count))
            {
                if (count > 1)
                    _operations[callback] = count - 1;
                else
                    _operations.Remove(callback);
            }
        }
    }

    /// <summary>
    /// Keep <paramref name="task"/>, which <paramref name="callback"/> started,
    /// pending until it ends, even once nothing waits for it.
    /// </summary>
    public void Track(Task task, string callback)
    {
        _tracked.RemoveAll(tracked => tracked.Task.IsCompleted);
        _tracked.Add((task, callback));
    }

    /// <summary>Run <paramref name="handler"/> at every tick from the next one on.</summary>
    public void AddUpdate(Action handler)
    {
        _updates.Add((handler, $"EditorApplication.Update handler {Name(handler)}"));
        Wake();
    }

    /// <summary>Stop running the latest added <paramref name="handler"/> equal to this one.</summary>
    public void RemoveUpdate(Action handler)
    {
        var index = _updates.FindLastIndex(update => update.Handler.Equals(handler));
        if (index >= 0)
            _updates.RemoveAt(index);
    }

    /// <summary>Run <paramref name="callback"/> once, at the next tick.</summary>
    public void Delay(Action callback)
    {
        _delayed.Add((callback, $"EditorApplication.DelayCall callback {Name(callback)}"));
        Wake();
    }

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
    /// What one <see cref="Tick"/> did and left behind.
    /// </summary>
    /// <param name="Ran">How many delayed calls and posted items ran (update handlers are not counted).</param>
    /// <param name="UpdatesSubscribed">
    /// An update handler is added, so the next tick has work to run.
    /// </param>
    /// <param name="WorkDue">
    /// More posted work was ready than one tick runs, so the rest is due at once.
    /// </param>
    internal readonly record struct SessionTick(int Ran, bool UpdatesSubscribed, bool WorkDue);

    /// <summary>
    /// One editor tick: the calls delayed before it, then the update
    /// handlers in the order they were added, then the posted work (see
    /// <see cref="Pump"/>).
    /// </summary>
    public SessionTick Tick()
    {
        if (_delayed.Count > 0 || _updates.Count > 0)
            RequireOwnerThread();
        var delayed = _delayed;
        _delayed = new();
        foreach (var (callback, name) in delayed)
            RunNamed(name, callback);
        var updates = _updates.ToArray();
        foreach (var (handler, name) in updates)
            RunNamed(name, handler);
        var ready = _ready.Count;
        var ran = delayed.Count + Pump();
        return new(ran, _updates.Count > 0, ready > PumpBound);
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
    /// Cancel <see cref="Stopping"/>, then run the work that resumes until
    /// none is posted, running or tracked, or until <paramref name="grace"/>
    /// has passed. The work still pending then is cut off by
    /// <see cref="Close"/>.
    /// </summary>
    public void Stop(TimeSpan grace)
    {
        Run(() => Report(_stopping.Cancel));
        var waited = Stopwatch.StartNew();
        while (true)
        {
            var ran = Pump();
            if (Settled() || waited.Elapsed >= grace)
                return;
            if (ran == 0)
                Thread.Sleep(SettlePoll);
        }
    }

    /// <summary>
    /// Drop the work left, the delayed calls and the update handlers, and
    /// every post from now on, so none runs once the code is going and none
    /// keeps it loaded. Returns the callbacks whose work was still pending,
    /// by name, so the cut-off can be reported.
    /// </summary>
    public IReadOnlyList<string> Close()
    {
        _closed = true;
        var pending = new List<string>();
        lock (_operations)
            pending.AddRange(_operations.Select(operation => Counted(operation.Key, operation.Value)));
        pending.AddRange(
            _tracked
                .Where(tracked => !tracked.Task.IsCompleted)
                .GroupBy(tracked => tracked.Name, StringComparer.Ordinal)
                .Select(group => Counted(group.Key, group.Count()))
        );
        if (pending.Count == 0 && !_ready.IsEmpty)
            pending.Add("work posted to the editor thread");
        _ready.Clear();
        _tracked.Clear();
        _updates.Clear();
        _delayed.Clear();
        pending.Sort(StringComparer.Ordinal);
        return pending;
    }

    private static string RunningCallback => CallbackName.Value ?? "an editor callback";

    // Have the host tick for what was just queued. The host counts one call
    // for all that waits, so every queued item makes it.
    private unsafe void Wake()
    {
        if (!_closed && _wake is not null)
            _wake(_session);
    }

    private bool Settled()
    {
        _tracked.RemoveAll(tracked => tracked.Task.IsCompleted);
        return _ready.IsEmpty && Volatile.Read(ref _pendingOperations) == 0 && _tracked.Count == 0;
    }

    private static string Counted(string callback, int count) => count == 1 ? callback : $"{callback} ({count} times)";

    private void RunNamed(string name, Action callback)
    {
        using var scope = Running(name);
        Run(() => Report(callback));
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

    /// <summary>Restores the callback name that was current when the scope began.</summary>
    internal readonly struct CallbackScope : IDisposable
    {
        private readonly string? _previous;

        public CallbackScope(string? previous) => _previous = previous;

        public void Dispose() => CallbackName.Value = _previous;
    }
}
