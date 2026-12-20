namespace Acacia.Engine.UI;

/// <summary>
/// Drag-and-drop event data for <c>"dragstart"</c>, <c>"drag"</c>, <c>"dragend"</c>,
/// <c>"dragenter"</c>, <c>"dragover"</c>, <c>"drop"</c>, and <c>"dragleave"</c>.
/// </summary>
public sealed class DragEvent : UIEvent
{
    internal DragEvent(
        in UIEventInit init,
        UIElementId source,
        UIElementId? dropTarget,
        float clientX,
        float clientY,
        UIValue value
    )
        : base(in init)
    {
        Source = source;
        DropTarget = dropTarget;
        ClientX = clientX;
        ClientY = clientY;
        Value = value;
    }

    public UIElementId Source { get; }
    public UIElementId? DropTarget { get; }
    public float ClientX { get; }
    public float ClientY { get; }
    public UIValue Value { get; }
}
