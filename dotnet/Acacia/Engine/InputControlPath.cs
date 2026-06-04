namespace Acacia.Engine;

internal static class InputControlPath
{
    internal static string Keyboard(Key key) => key switch
    {
        Key.ArrowUp => "ArrowUp",
        Key.ArrowDown => "ArrowDown",
        Key.ArrowLeft => "ArrowLeft",
        Key.ArrowRight => "ArrowRight",
        _ => DefinedName(key, nameof(key)),
    };

    internal static string Mouse(MouseButton button) => button switch
    {
        MouseButton.Left => "LeftButton",
        MouseButton.Right => "RightButton",
        MouseButton.Middle => "MiddleButton",
        MouseButton.Back => "Button4",
        MouseButton.Forward => "Button5",
        _ => DefinedName(button, nameof(button)),
    };

    internal static string Gamepad(GamepadButton button) => DefinedName(button, nameof(button));

    internal static string Gamepad(GamepadAxis axis) => DefinedName(axis, nameof(axis));

    private static string DefinedName<TEnum>(TEnum value, string name)
        where TEnum : struct, Enum
    {
        EnumGuards.ThrowIfUndefined(value, name);
        return value.ToString();
    }
}
