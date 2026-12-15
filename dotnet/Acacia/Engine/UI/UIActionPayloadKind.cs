namespace Acacia.Engine.UI;

/// <summary>Which payload an action carries. One kind per action.</summary>
public enum UIActionPayloadKind : uint
{
    None = 0,
    Mount = 1,
    Pointer = 2,
    Scroll = 3,
    Pinch = 4,
    Focus = 5,
    Value = 6,
    Command = 7,
    Drag = 8,
    Popup = 9,
    Wheel = 10,
}
