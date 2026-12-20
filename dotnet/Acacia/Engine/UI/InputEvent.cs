namespace Acacia.Engine.UI;

/// <summary>
/// Control input and change event data for <c>"input"</c>, <c>"change"</c>, and input <c>"cancel"</c>.
/// </summary>
public sealed class InputEvent : UIEvent
{
    internal InputEvent(in UIEventInit init, UIPropertyId property, UIValue value)
        : base(in init)
    {
        Property = property;
        Value = value;
    }

    public UIPropertyId Property { get; }
    public UIValue Value { get; }
}
