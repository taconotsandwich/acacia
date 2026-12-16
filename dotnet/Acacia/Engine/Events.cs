namespace Acacia.Engine;

/// <summary>Provides a typed event system for sending and reading events each frame.</summary>
public static class Events
{
    private static readonly List<Action> SwapActions = new();
    private static readonly List<Action> ClearActions = new();
    private static readonly List<WeakReference<AcaciaScript>> Scripts = new();
    private static readonly object Gate = new();
    private static int _registrationGeneration = 1;

    /// <summary>
    /// Queues a broadcast event. It is not visible immediately; it becomes readable and is dispatched
    /// to <see cref="IHandle{TEvent}"/> implementations when the engine swaps event buffers.
    /// </summary>
    /// <typeparam name="T">The event type.</typeparam>
    /// <param name="value">The event data to send.</param>
    public static void Send<T>(T value)
    {
        RegisterType<T>();
        EventBus<T>.Send(value);
    }

    public static void SendTo<T>(Node target, T value)
    {
        if (!target.IsAlive)
            throw new InvalidEntityException(
                (uint)(target.Inner.Bits & 0xFFFF_FFFF),
                "Cannot send an event to a destroyed node."
            );

        RegisterType<T>();
        EventBus<T>.SendTo(target, value);
    }

    public static void SendTo<T>(AcaciaScript target, T value)
    {
        ArgumentNullException.ThrowIfNull(target);
        RegisterType<T>();
        EventBus<T>.SendTo(target, value);
    }

    /// <summary>Returns events of type <typeparamref name="T"/> from the last completed event-buffer swap.</summary>
    /// <typeparam name="T">The event type.</typeparam>
    /// <returns>A read-only stream of events from the previous frame.</returns>
    public static EventStream<T> Read<T>() => EventBus<T>.Read();

    public static int Read<T>(Span<T> buffer) => EventBus<T>.CopyTo(buffer);

    internal static void Track(AcaciaScript script)
    {
        ArgumentNullException.ThrowIfNull(script);
        lock (Gate)
        {
            Scripts.Add(new WeakReference<AcaciaScript>(script));
        }
    }

    internal static void Swap()
    {
        Action[] actions;
        lock (Gate)
        {
            actions = SwapActions.ToArray();
        }

        foreach (var action in actions)
            action();
    }

    internal static void Dispatch<T>(IReadOnlyList<T> events)
    {
        if (events.Count == 0)
            return;

        WeakReference<AcaciaScript>[] scripts;
        lock (Gate)
        {
            Scripts.RemoveAll(script => !script.TryGetTarget(out _));
            scripts = Scripts.ToArray();
        }

        foreach (var weakScript in scripts)
        {
            if (weakScript.TryGetTarget(out var script))
            {
                RunAsScript<IHandle<T>, IReadOnlyList<T>>(script, events, static (handler, list) =>
                {
                    foreach (var value in list)
                        handler.Handle(value);
                });
            }
        }
    }

    internal static void RunAsScript<THandler, TState>(
        AcaciaScript script,
        TState state,
        Action<THandler, TState> action
    )
        where THandler : class
    {
        if (!script.Enabled || script is not THandler handler)
            return;

        AcaciaScript? previous = AcaciaScript.Current;
        AcaciaScript.Current = script;
        try
        {
            action(handler, state);
        }
        finally
        {
            AcaciaScript.Current = previous;
        }
    }

    internal static void ClearForTests() => Clear();

    internal static void Clear()
    {
        Action[] clearActions;
        lock (Gate)
        {
            clearActions = ClearActions.ToArray();
            SwapActions.Clear();
            ClearActions.Clear();
            Scripts.Clear();
            _registrationGeneration++;
        }
        foreach (Action clear in clearActions)
            clear();
    }

    private static class EventTypeSlot<T>
    {
        internal static int Generation;
    }

    private static void RegisterType<T>()
    {
        lock (Gate)
        {
            if (EventTypeSlot<T>.Generation != _registrationGeneration)
            {
                EventTypeSlot<T>.Generation = _registrationGeneration;
                SwapActions.Add(EventBus<T>.SwapAndDispatch);
                ClearActions.Add(EventBus<T>.Clear);
            }
        }
    }
}
