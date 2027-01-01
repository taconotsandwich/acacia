using System.Numerics;
using Acacia.Engine.Window;

namespace Acacia.Engine.UI;

/// <summary>One DOM UI event delivered to a listener or editor surface handler.</summary>
public class UIEvent
{
    internal const uint Canceled = 1;
    internal const uint Stopped = 2;
    internal const uint Immediate = 4;

    private bool _passive;

    /// <summary>Construct a synthetic (untrusted) DOM event for <see cref="Element.DispatchEvent"/>.</summary>
    public UIEvent(string eventType, bool bubbles = false, bool cancelable = false)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(eventType);
        EventType = eventType;
        Target = Element.FromWire(0);
        CurrentTarget = Element.FromWire(0);
        DispatchPhase = UIDispatchPhase.Target;
        Bubbles = bubbles;
        Cancelable = cancelable;
        Composed = false;
        IsTrusted = false;
        Frame = 0;
        Sequence = 0;
        Window = WindowId.Primary;
        Modifiers = UIActionModifiers.None;
        AuthoredId = string.Empty;
        CollectionView = null;
        CollectionKey = null;
        Subject = 0;
        ScrollDelta = null;
    }

    internal UIEvent(in UIEventInit init)
    {
        EventType = init.EventType;
        Target = init.Target;
        CurrentTarget = init.CurrentTarget;
        DispatchPhase = init.DispatchPhase;
        Bubbles = init.Bubbles;
        Cancelable = init.Cancelable;
        Composed = init.Composed;
        IsTrusted = init.IsTrusted;
        Frame = init.Frame;
        Sequence = init.Sequence;
        Window = init.Window;
        Modifiers = init.Modifiers;
        AuthoredId = init.AuthoredId;
        CollectionView = init.CollectionView;
        CollectionKey = init.CollectionKey;
        Subject = init.Subject;
        ScrollDelta = init.ScrollDelta;
    }

    internal ulong Sequence { get; }
    internal uint Outcome { get; private set; }

    /// <summary>Lowercase DOM event name (for example <c>"click"</c>, <c>"keydown"</c>, <c>"input"</c>).</summary>
    public string EventType { get; }

    /// <summary>Deepest element the event originated on.</summary>
    public Element Target { get; }

    /// <summary>Element whose listener is currently handling the event.</summary>
    public Element CurrentTarget { get; }

    /// <summary>Which DOM dispatch phase delivered this event.</summary>
    public UIDispatchPhase DispatchPhase { get; }

    /// <summary>Whether this event bubbles toward ancestors after the target phase.</summary>
    public bool Bubbles { get; }

    /// <summary>Whether a non-passive listener may cancel this event's default action.</summary>
    public bool Cancelable { get; }

    /// <summary>Whether this event is composed under DOM rules.</summary>
    public bool Composed { get; }

    /// <summary>Whether a listener has canceled this event's default action.</summary>
    public bool DefaultPrevented => (Outcome & Canceled) != 0;

    /// <summary>Whether this event was synthesized by the engine rather than user code.</summary>
    public bool IsTrusted { get; }

    /// <summary>Frame number that produced this event.</summary>
    public ulong Frame { get; }

    /// <summary>The window this event came from.</summary>
    public WindowId Window { get; }

    /// <summary>Keyboard modifier flags held when this event occurred.</summary>
    public UIActionModifiers Modifiers { get; }

    /// <summary>Authored <c>acacia-id</c> or <c>id</c> of the target element.</summary>
    public string AuthoredId { get; }

    /// <summary>Collection view owning the target element, when it belongs to a projected collection item.</summary>
    public Element? CollectionView { get; }

    /// <summary>Stable row key of the projected collection item containing the target element, if any.</summary>
    public UICollectionKey? CollectionKey { get; }

    /// <summary>
    /// Subject identifier (property id for transitions/input/change, keyframes id for animations, or zero).
    /// </summary>
    public uint Subject { get; }

    /// <summary>Scroll delta for <c>"scroll"</c> events.</summary>
    public Vector2? ScrollDelta { get; }

    /// <summary>Cancel the default action of a cancelable event (ignored for passive listeners).</summary>
    public void PreventDefault()
    {
        if (!_passive && Cancelable)
            Outcome |= Canceled;
    }

    /// <summary>Prevent the event from visiting subsequent nodes in capture or bubble phase.</summary>
    public void StopPropagation() => Outcome |= Stopped;

    /// <summary>Prevent any remaining listeners on the current node and all subsequent nodes from running.</summary>
    public void StopImmediatePropagation() => Outcome |= Stopped | Immediate;

    internal void BeginDispatch(bool passive, uint outcome)
    {
        _passive = passive;
        Outcome = outcome;
    }
}
