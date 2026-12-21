namespace Acacia.Engine.UI;

/// <summary>Focus event data for <c>"focus"</c>, <c>"blur"</c>, <c>"focusin"</c>, and <c>"focusout"</c>.</summary>
public sealed class FocusEvent : UIEvent
{
    internal FocusEvent(in UIEventInit init, Element? relatedTarget)
        : base(in init)
    {
        RelatedTarget = relatedTarget;
    }

    public Element? RelatedTarget { get; }
}
