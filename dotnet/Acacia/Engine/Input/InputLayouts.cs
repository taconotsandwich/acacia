namespace Acacia.Engine.Input;

public static class InputLayouts
{
    public static InputDeviceLayout Keyboard => new(InputNames.Parse(2, "Keyboard"u8));
    public static InputDeviceLayout Mouse => new(InputNames.Parse(2, "Mouse"u8));
    public static InputDeviceLayout Gamepad => new(InputNames.Parse(2, "Gamepad"u8));
    public static InputDeviceLayout Touchscreen => new(InputNames.Parse(2, "TouchScreen"u8));
}
