namespace Acacia.Engine.UI;

/// <summary>
/// Pointer event data for <c>"pointerenter"</c>, <c>"pointermove"</c>, <c>"pointerleave"</c>,
/// <c>"pointerdown"</c>, <c>"pointerup"</c>, <c>"pointercancel"</c>, <c>"click"</c>, <c>"dblclick"</c>,
/// and <c>"contextmenu"</c>.
/// </summary>
public sealed class PointerEvent : UIEvent
{
    internal PointerEvent(in UIEventInit init, in UIPointerFacts facts)
        : base(in init)
    {
        PointerId = facts.Pointer;
        PointerType = facts.PointerType;
        Button = facts.Button;
        Buttons = facts.Buttons;
        ClientX = facts.Window.X;
        ClientY = facts.Window.Y;
        MovementX = facts.Delta.X;
        MovementY = facts.Delta.Y;
        Pressure = facts.Pressure;
        ClickCount = facts.ClickCount;
    }

    public UIPointerId PointerId { get; }
    public UIPointerType PointerType { get; }
    public UIPointerButton Button { get; }
    public UIPointerButtons Buttons { get; }
    public float ClientX { get; }
    public float ClientY { get; }
    public float MovementX { get; }
    public float MovementY { get; }
    public float Pressure { get; }
    public int ClickCount { get; }
}
