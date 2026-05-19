using System.Numerics;

namespace Acacia.Engine;

public enum UIEventType : byte
{
    Mounted = 0,
    Unmounted = 1,
    PointerEnter = 2,
    PointerExit = 3,
    PointerDown = 4,
    PointerUp = 5,
    Click = 6,
    Scroll = 7,
}

public readonly struct UIEvent
{
    internal UIEvent(
        UIEventType type,
        EntityRef canvas,
        Element target,
        Vector2 position,
        Vector2 delta,
        byte button)
    {
        Type = type;
        Canvas = canvas;
        Target = target;
        Position = position;
        Delta = delta;
        Button = button;
    }

    public UIEventType Type { get; }
    public EntityRef Canvas { get; }
    public Element Target { get; }
    public Vector2 Position { get; }
    public Vector2 Delta { get; }
    public byte Button { get; }
}
