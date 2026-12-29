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
                throw new InvalidEntityException(0, "Cannot send an event to an empty node target.");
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
    private static readonly Dictionary<ulong, List<T>> FrontTargetedByEntity = new();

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

        FrontTargetedByEntity.Clear();
        foreach (var targeted in _frontTargeted)
        {
            if (!targeted.HasEntityTarget)
                continue;
            if (!FrontTargetedByEntity.TryGetValue(targeted.TargetEntityBits, out var list))
            {
                list = new List<T>();
                FrontTargetedByEntity.Add(targeted.TargetEntityBits, list);
            }
            list.Add(targeted.Value);
        }
    }

    internal static void RemoveEntity(ulong entityBits)
    {
        FrontTargetedByEntity.Remove(entityBits);
        _frontTargeted.RemoveAll(targeted => targeted.TargetEntityBits == entityBits);
        _backTargeted.RemoveAll(targeted => targeted.TargetEntityBits == entityBits);
    }

    internal static void SwapAndDispatch()
    {
        Swap();
        Events.Dispatch(_frontBroadcast);

        foreach (var targeted in _frontTargeted)
        {
            if (targeted.HasEntityTarget)
            {
                foreach (var nodeScript in ScriptLookup.GetScripts(new Entity(targeted.TargetEntityBits)))
                    DispatchTo(nodeScript, targeted.Value);
                continue;
            }

            if (targeted.Target != null && targeted.Target.TryGetTarget(out var script))
                DispatchTo(script, targeted.Value);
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
        FrontTargetedByEntity.Clear();
    }
}
