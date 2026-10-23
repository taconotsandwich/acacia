using System.Buffers;
using System.Reflection;

namespace Acacia.Engine;

/// <summary>The input events a handler can subscribe to.</summary>
internal enum InputHandlerEvent : byte
{
    Started,
    Performed,
    Canceled,
    Actuated,
    SchemeChanged,
    DeviceChanged,
    UnpairedDeviceUsed,
    RebindFinished,
}

/// <summary>One subscribed handler: its delegate, its owner and its place in the run order.</summary>
internal abstract class InputHandler
{
    protected InputHandler(Delegate handler)
    {
        // A method group, or a lambda that captures only `this`, targets its
        // script; any other delegate belongs to the script whose callback is
        // subscribing it, else to the session.
        Owner = handler.Target as AcaciaScript ?? AcaciaScript.Current;
        Order = Owner?.GetType().GetCustomAttribute<ExecutionOrderAttribute>(inherit: true)?.Value ?? 0;
    }

    /// <summary>The script that owns the handler, or null when the session owns it.</summary>
    internal AcaciaScript? Owner { get; }

    /// <summary>The owner's <see cref="ExecutionOrderAttribute"/> value; 0 for the session.</summary>
    internal int Order { get; }

    /// <summary>Set when the handler leaves the table, so a dispatch already running skips it.</summary>
    internal bool Removed;

    internal abstract Delegate Delegate { get; }

    /// <summary>Called instead of running the handler while its owner is disabled.</summary>
    internal virtual void OnSkipped()
    {
    }

    /// <summary>Called once when the handler leaves the table.</summary>
    internal virtual void OnRemoved()
    {
    }
}

/// <summary>Runs one handler with one event's arguments. A struct, so a dispatch allocates nothing.</summary>
internal interface IInputHandlerInvoker
{
    void Invoke(InputHandler handler);
}

/// <summary>
/// Every input handler of one <see cref="InputSession"/>, keyed by (user,
/// source, event). The source is the action id for action events and 0 for
/// events that have none. Fixed-step handlers form one list of their own,
/// so every step runs them in one order. Ending the session drops the table.
/// </summary>
internal sealed class InputHandlerTable
{
    private readonly Dictionary<(int User, ulong Source, InputHandlerEvent Event), List<InputHandler>> _entries = new();

    private readonly List<InputHandler> _steps = new();

    // How many action entries of each user have handlers, so a frame drains
    // only the users someone listens to.
    private readonly Dictionary<int, int> _actionEntryCounts = new();

    /// <summary>Receives the warning for a destroyed owner; tests replace it.</summary>
    internal static Action<string> WarningSink = static message => Debug.LogWarningAlways(message, "Input");

    /// <summary>The users with action handlers, in no order.</summary>
    internal Dictionary<int, int>.KeyCollection ActionUsers => _actionEntryCounts.Keys;

    /// <summary>
    /// Adds a handler after every handler of a lower or equal order, so one
    /// event runs its handlers by owner order, then in subscription order.
    /// </summary>
    internal void Add(int user, ulong source, InputHandlerEvent kind, InputHandler handler)
    {
        var key = (user, source, kind);
        if (!_entries.TryGetValue(key, out var list))
        {
            list = new List<InputHandler>();
            _entries[key] = list;
            if (IsAction(kind))
                _actionEntryCounts[user] = _actionEntryCounts.GetValueOrDefault(user) + 1;
        }
        Insert(list, handler);
    }

    internal IReadOnlyList<InputHandlerInfo> Snapshot()
    {
        var result = new List<InputHandlerInfo>();
        foreach (var (key, list) in _entries.OrderBy(entry => entry.Key.User)
                     .ThenBy(entry => entry.Key.Source).ThenBy(entry => entry.Key.Event))
        {
            if (key.Event == InputHandlerEvent.SchemeChanged)
                continue;
            foreach (InputHandler handler in list)
            {
                if (handler.Removed)
                    continue;
                AcaciaScript? owner = handler.Owner;
                MethodInfo method = handler.Delegate.Method;
                result.Add(new InputHandlerInfo(
                    key.User, key.Source, key.Event.ToString(),
                    owner?.GetType().FullName ?? "Session", handler.Order,
                    $"{method.DeclaringType?.FullName}.{method.Name}",
                    owner is null || (!owner.IsDestroyed && owner.IsLifecycleActive)));
            }
        }
        return result.AsReadOnly();
    }

    /// <summary>Adds a fixed-step handler, ordered as <see cref="Add"/> orders one event's handlers.</summary>
    internal void AddStep(InputStepHandler handler) => Insert(_steps, handler);

    private static void Insert(List<InputHandler> list, InputHandler handler)
    {
        int index = list.Count;
        while (index > 0 && list[index - 1].Order > handler.Order)
            index--;
        list.Insert(index, handler);
    }

    /// <summary>Removes the last subscription of <paramref name="handler"/>, as <c>-=</c> on a multicast delegate does.</summary>
    internal void Remove(int user, ulong source, InputHandlerEvent kind, Delegate handler)
    {
        var key = (user, source, kind);
        if (!_entries.TryGetValue(key, out var list))
            return;
        for (int i = list.Count - 1; i >= 0; i--)
        {
            if (!list[i].Delegate.Equals(handler))
                continue;
            RemoveAt(list, i);
            break;
        }
        if (list.Count == 0)
            RemoveEntry(key);
    }

    /// <summary>Removes the last fixed-step subscription of <paramref name="handler"/> to <paramref name="user"/>'s map.</summary>
    internal void RemoveStep(int user, ulong map, Delegate handler)
    {
        for (int i = _steps.Count - 1; i >= 0; i--)
        {
            var step = (InputStepHandler)_steps[i];
            if (step.User != user || step.Map != map || !step.Delegate.Equals(handler))
                continue;
            RemoveAt(_steps, i);
            return;
        }
    }

    /// <summary>Drops every handler; a dispatch already running skips the rest.</summary>
    internal void Clear()
    {
        foreach (List<InputHandler> list in _entries.Values)
        {
            foreach (InputHandler handler in list)
                Retire(handler);
        }
        foreach (InputHandler handler in _steps)
            Retire(handler);
        _entries.Clear();
        _steps.Clear();
        _actionEntryCounts.Clear();
    }

    /// <summary>
    /// Runs the handlers of one event over a pooled snapshot: a handler added
    /// while it runs first sees the next event, and one removed while it runs
    /// is skipped at once. A disabled owner's handlers are skipped; a destroyed
    /// owner's handlers are removed, with one warning.
    /// </summary>
    internal void Dispatch<TInvoker>(int user, ulong source, InputHandlerEvent kind, ref TInvoker invoker)
        where TInvoker : struct, IInputHandlerInvoker
    {
        if (_entries.TryGetValue((user, source, kind), out var list))
            Run(list, ref invoker);
    }

    /// <summary>Runs every fixed-step handler once, as <see cref="Dispatch"/> runs one event's.</summary>
    internal void DispatchSteps()
    {
        if (_steps.Count == 0)
            return;
        var invoker = new StepInvoker();
        Run(_steps, ref invoker);
    }

    private void Run<TInvoker>(List<InputHandler> list, ref TInvoker invoker)
        where TInvoker : struct, IInputHandlerInvoker
    {
        int count = list.Count;
        InputHandler[] handlers = ArrayPool<InputHandler>.Shared.Rent(count);
        try
        {
            list.CopyTo(handlers);
            for (int i = 0; i < count; i++)
            {
                InputHandler handler = handlers[i];
                if (handler.Removed)
                    continue;
                AcaciaScript? owner = handler.Owner;
                if (owner is not null)
                {
                    if (owner.IsDestroyed)
                    {
                        RemoveOwner(owner);
                        continue;
                    }
                    if (!owner.IsLifecycleActive)
                    {
                        handler.OnSkipped();
                        continue;
                    }
                }
                AcaciaScript? previous = AcaciaScript.Current;
                AcaciaScript.Current = owner;
                try
                {
                    invoker.Invoke(handler);
                }
                finally
                {
                    AcaciaScript.Current = previous;
                }
            }
        }
        finally
        {
            ArrayPool<InputHandler>.Shared.Return(handlers, clearArray: true);
        }
    }

    private void RemoveOwner(AcaciaScript owner)
    {
        List<(int, ulong, InputHandlerEvent)>? emptied = null;
        foreach (var (key, list) in _entries)
        {
            RemoveOwned(list, owner);
            if (list.Count == 0)
                (emptied ??= new()).Add(key);
        }
        RemoveOwned(_steps, owner);
        if (emptied is not null)
        {
            foreach (var key in emptied)
                RemoveEntry(key);
        }
        WarningSink(
            $"Removed the input handlers of destroyed script '{owner.GetType().FullName}'. " +
            "Unsubscribe them in OnDestroy to drop them without this warning.");
    }

    private static void RemoveOwned(List<InputHandler> list, AcaciaScript owner)
    {
        for (int i = list.Count - 1; i >= 0; i--)
        {
            if (ReferenceEquals(list[i].Owner, owner))
                RemoveAt(list, i);
        }
    }

    private static void RemoveAt(List<InputHandler> list, int index)
    {
        InputHandler handler = list[index];
        list.RemoveAt(index);
        Retire(handler);
    }

    private static void Retire(InputHandler handler)
    {
        handler.Removed = true;
        handler.OnRemoved();
    }

    private void RemoveEntry((int User, ulong Source, InputHandlerEvent Event) key)
    {
        _entries.Remove(key);
        if (!IsAction(key.Event))
            return;
        int remaining = _actionEntryCounts[key.User] - 1;
        if (remaining == 0)
            _actionEntryCounts.Remove(key.User);
        else
            _actionEntryCounts[key.User] = remaining;
    }

    private static bool IsAction(InputHandlerEvent kind) =>
        kind is InputHandlerEvent.Started or InputHandlerEvent.Performed
            or InputHandlerEvent.Canceled or InputHandlerEvent.Actuated;

    private struct StepInvoker : IInputHandlerInvoker
    {
        public void Invoke(InputHandler handler) => ((InputStepHandler)handler).Step();
    }
}
