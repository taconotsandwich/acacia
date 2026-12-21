namespace Acacia.Engine.UI;

/// <summary>Popup and disclosure toggle event data for <c>"toggle"</c>.</summary>
public sealed class ToggleEvent : UIEvent
{
    internal ToggleEvent(in UIEventInit init, Element popup, bool isOpen, UIPopupReason reason)
        : base(in init)
    {
        Popup = popup;
        IsOpen = isOpen;
        Reason = reason;
    }

    public Element Popup { get; }
    public bool IsOpen { get; }
    public UIPopupReason Reason { get; }
}
