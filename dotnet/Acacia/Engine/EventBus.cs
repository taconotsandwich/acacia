using System.Runtime.InteropServices;

namespace Acacia.Engine;

/// <summary>Double-buffered event storage for a single event type, enabling frame-delayed reads.</summary>
internal static class EventBus<T>
{
    private readonly struct TargetedEvent
    {
        public TargetedEvent(AcaciaScript target, T value)
        {
            ArgumentNullException.ThrowIfNull(target);
            Target = new WeakReference<AcaciaScript>(target);
            Value = value;
        }

        public WeakReference<AcaciaScript>? Target { get; }

        public ulong TargetEntityBits { get; }

        public T Value { get; }

        public bool HasEntityTarget => TargetEntityBits != 0;

        public TargetedEvent(Node target, T value)
        {
            ArgumentNullException.ThrowIfNull(target);
            if (target.Inner.Bits == 0)
                throw new InvalidEntityException(default, "Cannot send an event to an empty node target.");
            Target = null;
            TargetEntityBits = target.Inner.Bits;
            Value = value;
        }
    }

    private static List<T> _frontBroadcast = new();
    private static List<T> _backBroadcast = new();
    private static List<T> _frontRead = new();
    private static List<TargetedEvent> _frontTargeted = new();
    private static List<TargetedEvent> _backTargeted = new();
    private static readonly List<TargetedEvent> DispatchTargeted = new();
    private static readonly Dictionary<ulong, List<T>> FrontTargetedByEntity = new();
    private static readonly List<List<T>> RetiredEntityLists = new();
    private static readonly Stack<List<T>> EntityListPool = new();

    internal static int PooledListCountForTests => EntityListPool.Count;

    internal static void Send(T value) => _backBroadcast.Add(value);

    internal static void SendTo(AcaciaScript target, T value)
    {
        ArgumentNullException.ThrowIfNull(target);
        _backTargeted.Add(new TargetedEvent(target, value));
    }

    internal static void SendTo(Node target, T value) => _backTargeted.Add(new TargetedEvent(target, value));

    internal static EventStream<T> Read() => new(CollectionsMarshal.AsSpan(_frontRead));

    internal static EventStream<T> ReadFor(ulong entityBits) =>
        FrontTargetedByEntity.TryGetValue(entityBits, out var list)
            ? new EventStream<T>(CollectionsMarshal.AsSpan(list))
            : default;

    internal static int CopyTo(Span<T> buffer)
    {
        var source = CollectionsMarshal.AsSpan(_frontRead);
        int count = Math.Min(source.Length, buffer.Length);
        source[..count].CopyTo(buffer);
        return count;
    }

    internal static void Swap()
    {
        (_frontBroadcast, _backBroadcast) = (_backBroadcast, _frontBroadcast);
        _backBroadcast.Clear();

        (_frontTargeted, _backTargeted) = (_backTargeted, _frontTargeted);
        _backTargeted.Clear();

        _frontRead.Clear();
        _frontRead.AddRange(_frontBroadcast);

        if (RetiredEntityLists.Count > 0)
        {
            for (int i = 0; i < RetiredEntityLists.Count; i++)
            {
                List<T> retired = RetiredEntityLists[i];
                retired.Clear();
                EntityListPool.Push(retired);
            }
            RetiredEntityLists.Clear();
        }

        if (FrontTargetedByEntity.Count > 0)
        {
            foreach (var list in FrontTargetedByEntity.Values)
            {
                list.Clear();
                EntityListPool.Push(list);
            }
            FrontTargetedByEntity.Clear();
        }
        foreach (var targeted in _frontTargeted)
        {
            if (!targeted.HasEntityTarget)
                continue;
            if (!FrontTargetedByEntity.TryGetValue(targeted.TargetEntityBits, out var list))
            {
                list = EntityListPool.Count > 0 ? EntityListPool.Pop() : new List<T>();
                FrontTargetedByEntity.Add(targeted.TargetEntityBits, list);
            }
            list.Add(targeted.Value);
        }
    }

    internal static void RemoveEntity(ulong entityBits)
    {
        if (FrontTargetedByEntity.Count > 0 && FrontTargetedByEntity.Remove(entityBits, out var removed))
            RetiredEntityLists.Add(removed);
        RemoveEntityFrom(_frontTargeted, entityBits);
        RemoveEntityFrom(_backTargeted, entityBits);
    }

    private static void RemoveEntityFrom(List<TargetedEvent> events, ulong entityBits)
    {
        int count = events.Count;
        if (count == 0)
            return;

        int write = 0;
        for (int read = 0; read < count; read++)
        {
            TargetedEvent entry = events[read];
            if (entry.TargetEntityBits != entityBits)
            {
                if (write != read)
                    events[write] = entry;
                write++;
            }
        }
        if (write < count)
            events.RemoveRange(write, count - write);
    }

    internal static void SwapAndDispatch()
    {
        Swap();
        Events.Dispatch(_frontBroadcast);

        if (_frontTargeted.Count == 0)
            return;

        DispatchTargeted.Clear();
        DispatchTargeted.AddRange(_frontTargeted);
        try
        {
            for (int i = 0; i < DispatchTargeted.Count; i++)
            {
                var targeted = DispatchTargeted[i];
                if (targeted.HasEntityTarget)
                {
                    if (!FrontTargetedByEntity.ContainsKey(targeted.TargetEntityBits))
                        continue;

                    foreach (var nodeScript in ScriptLookup.GetScripts(new Entity(targeted.TargetEntityBits)))
                    {
                        if (!FrontTargetedByEntity.ContainsKey(targeted.TargetEntityBits))
                            break;
                        DispatchTo(nodeScript, targeted.Value);
                    }
                    continue;
                }

                if (targeted.Target != null && targeted.Target.TryGetTarget(out var script))
                    DispatchTo(script, targeted.Value);
            }
        }
        finally
        {
            DispatchTargeted.Clear();
        }
    }

    private static void DispatchTo(AcaciaScript script, T value) =>
        Events.RunAsScript<IHandle<T>, T>(script, value, static (handler, item) => handler.Handle(item));

    internal static void Clear()
    {
        _frontBroadcast.Clear();
        _backBroadcast.Clear();
        _frontRead.Clear();
        _frontTargeted.Clear();
        _backTargeted.Clear();
        DispatchTargeted.Clear();
        foreach (var list in FrontTargetedByEntity.Values)
            list.Clear();
        FrontTargetedByEntity.Clear();
        for (int i = 0; i < RetiredEntityLists.Count; i++)
            RetiredEntityLists[i].Clear();
        RetiredEntityLists.Clear();
        EntityListPool.Clear();
    }
}
