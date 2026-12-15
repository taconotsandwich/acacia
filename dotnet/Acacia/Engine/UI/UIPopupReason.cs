namespace Acacia.Engine.UI;

/// <summary>
/// Why a popup opened or closed. A popup opens for one of the first five
/// reasons and closes for the first or one of the last seven.
/// </summary>
public enum UIPopupReason : uint
{
    Programmatic = 0,
    Invoke = 1,
    ContextPointer = 2,
    Focus = 3,
    Hover = 4,
    Submit = 5,
    Cancel = 6,
    ClickAway = 7,
    Escape = 8,
    FocusLost = 9,
    OwnerUnmounted = 10,
    Replaced = 11,
}
