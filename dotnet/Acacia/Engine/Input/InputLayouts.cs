namespace Acacia.Engine.Input;

public static class InputLayouts
{
    public static InputDeviceLayout Keyboard => new(InputNames.Parse(2, "Keyboard"u8));
    public static InputDeviceLayout Mouse => new(InputNames.Parse(2, "Mouse"u8));
    public static InputDeviceLayout Gamepad => new(InputNames.Parse(2, "Gamepad"u8));
    public static InputDeviceLayout Touchscreen => new(InputNames.Parse(2, "TouchScreen"u8));
    public static InputDeviceLayout Pen => new(InputNames.Parse(2, "Pen"u8));
    public static InputDeviceLayout Gyroscope => new(InputNames.Parse(2, "Gyroscope"u8));
    public static InputDeviceLayout Accelerometer => new(InputNames.Parse(2, "Accelerometer"u8));
    public static InputDeviceLayout AttitudeSensor => new(InputNames.Parse(2, "AttitudeSensor"u8));
}
