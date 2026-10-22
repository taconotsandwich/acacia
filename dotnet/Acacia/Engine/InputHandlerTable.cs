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
}

/// <summary>Runs one handler with one event's arguments. A struct, so a dispatch allocates nothing.</summary>
internal interface IInputHandlerInvoker
{
    void Invoke(InputHandler handler);
}

/// <summary>
/// Every input handler of one <see cref="InputSession"/>, keyed by (user,
/// source, event). The source is the action id for action events and 0 for
/// events that have none. Ending the session drops the table.
/// </summary>
internal sealed class InputHandlerTable
{
    private readonly Dictionary<(int User, ulong Source, InputHandlerEvent Event), List<InputHandler>> _entries = new();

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
            if (kind != InputHandlerEvent.SchemeChanged)
                _actionEntryCounts[user] = _actionEntryCounts.GetValueOrDefault(user) + 1;
        }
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
            list[i].Removed = true;
            list.RemoveAt(i);
            break;
        }
        if (list.Count == 0)
            RemoveEntry(key);
    }

    /// <summary>Drops every handler; a dispatch already running skips the rest.</summary>
    internal void Clear()
    {
        foreach (List<InputHandler> list in _entries.Values)
        {
            foreach (InputHandler handler in list)
                handler.Removed = true;
        }
        _entries.Clear();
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
        if (!_entries.TryGetValue((user, source, kind), out var list))
            return;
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
                        continue;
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
            for (int i = list.Count - 1; i >= 0; i--)
            {
                if (!ReferenceEquals(list[i].Owner, owner))
                    continue;
                list[i].Removed = true;
                list.RemoveAt(i);
            }
            if (list.Count == 0)
                (emptied ??= new()).Add(key);
        }
        if (emptied is not null)
        {
            foreach (var key in emptied)
                RemoveEntry(key);
        }
        WarningSink(
            $"Removed the input handlers of destroyed script '{owner.GetType().FullName}'. " +
            "Unsubscribe them in OnDestroy to drop them without this warning.");
    }

    private void RemoveEntry((int User, ulong Source, InputHandlerEvent Event) key)
    {
        _entries.Remove(key);
        if (key.Event == InputHandlerEvent.SchemeChanged)
            return;
        int remaining = _actionEntryCounts[key.User] - 1;
        if (remaining == 0)
            _actionEntryCounts.Remove(key.User);
        else
            _actionEntryCounts[key.User] = remaining;
    }
}
