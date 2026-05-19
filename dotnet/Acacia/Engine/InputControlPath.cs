namespace Acacia.Engine;

internal static class InputControlPath
{
    internal static string Keyboard(Key key) => key switch
    {
        Key.ArrowUp => "ArrowUp",
        Key.ArrowDown => "ArrowDown",
        Key.ArrowLeft => "ArrowLeft",
        Key.ArrowRight => "ArrowRight",
        _ => key.ToString(),
    };

    internal static string Mouse(MouseButton button) => button switch
    {
        MouseButton.Left => "LeftButton",
        MouseButton.Right => "RightButton",
        MouseButton.Middle => "MiddleButton",
        MouseButton.Back => "Button4",
        MouseButton.Forward => "Button5",
        _ => button.ToString(),
    };

    internal static string Gamepad(GamepadButton button) => button.ToString();

    internal static string Gamepad(GamepadAxis axis) => axis.ToString();
}
