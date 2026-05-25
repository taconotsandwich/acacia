using System.Numerics;
using Acacia.Engine;

namespace Acacia.UI;

public enum UiEventType : byte
{
    Mounted = 0,
    Unmounted = 1,
    PointerEnter = 2,
    PointerExit = 3,
    PointerDown = 4,
    PointerUp = 5,
    Click = 6,
    Scroll = 7,
    Change = 8,
    KeyDown = 9,
    KeyUp = 10,
}

public enum UiPropagationPhase
{
    TrickleDown,
    Target,
    BubbleUp,
}

public class UiEvent
{
    internal UiEvent(
        UiEventType type,
        UiPanel? panel,
        VisualElement target,
        Vector2 position,
        Vector2 delta,
        byte button)
    {
        Type = type;
        Panel = panel;
        Target = target;
        Position = position;
        Delta = delta;
        Button = button;
    }

    public UiEventType Type { get; }
    public UiPanel? Panel { get; }
    public VisualElement Target { get; }
    public VisualElement? CurrentTarget { get; internal set; }
    public Vector2 Position { get; }
    public Vector2 Delta { get; }
    public byte Button { get; }
    public UiPropagationPhase Phase { get; internal set; } = UiPropagationPhase.Target;
    public bool IsPropagationStopped { get; private set; }
    public bool IsDefaultPrevented { get; private set; }

    public void StopPropagation() => IsPropagationStopped = true;

    public void PreventDefault() => IsDefaultPrevented = true;
}

public sealed class ClickEvent : UiEvent
{
    internal ClickEvent(UiPanel? panel, VisualElement target, Vector2 position, byte button)
        : base(UiEventType.Click, panel, target, position, Vector2.Zero, button)
    {
    }
}

public sealed class PointerEvent : UiEvent
{
    internal PointerEvent(
        UiEventType type,
        UiPanel? panel,
        VisualElement target,
        Vector2 position,
        Vector2 delta,
        byte button)
        : base(type, panel, target, position, delta, button)
    {
    }
}

public sealed class ChangeEvent<T> : UiEvent
{
    public ChangeEvent(VisualElement target, T previousValue, T newValue)
        : base(UiEventType.Change, panel: null, target, Vector2.Zero, Vector2.Zero, button: 0)
    {
        PreviousValue = previousValue;
        NewValue = newValue;
    }

    public T PreviousValue { get; }
    public T NewValue { get; }
}

public sealed class KeyEvent : UiEvent
{
    public KeyEvent(UiEventType type, VisualElement target, string key)
        : base(type, panel: null, target, Vector2.Zero, Vector2.Zero, button: 0)
    {
        Key = key;
    }

    public string Key { get; }
}
