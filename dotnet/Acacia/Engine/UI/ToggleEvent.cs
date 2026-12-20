namespace Acacia.Engine.UI;

/// <summary>Popup and disclosure toggle event data for <c>"toggle"</c>.</summary>
public sealed class ToggleEvent : UIEvent
{
    internal ToggleEvent(in UIEventInit init, UIElementId popup, bool isOpen, UIPopupReason reason)
        : base(in init)
    {
        Popup = popup;
        IsOpen = isOpen;
        Reason = reason;
    }

    public UIElementId Popup { get; }
    public bool IsOpen { get; }
    public UIPopupReason Reason { get; }
}
