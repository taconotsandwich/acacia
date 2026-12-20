namespace Acacia.Engine.UI;

/// <summary>Wheel event data for <c>"wheel"</c>.</summary>
public sealed class WheelEvent : UIEvent
{
    internal WheelEvent(
        in UIEventInit init,
        float deltaX,
        float deltaY,
        UIWheelDeltaMode deltaMode,
        float clientX,
        float clientY
    )
        : base(in init)
    {
        DeltaX = deltaX;
        DeltaY = deltaY;
        DeltaMode = deltaMode;
        ClientX = clientX;
        ClientY = clientY;
    }

    public float DeltaX { get; }
    public float DeltaY { get; }
    public UIWheelDeltaMode DeltaMode { get; }
    public float ClientX { get; }
    public float ClientY { get; }
}
