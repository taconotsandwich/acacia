using System.Numerics;

namespace Acacia.Engine;

public readonly struct GamepadDevice
{
    private GamepadDevice(InputDevice device) => Device = device;
    public InputDevice Device { get; }
    public static bool TryOf(InputDevice device, out GamepadDevice gamepad)
    {
        bool valid = device.Is(InputLayouts.Gamepad);
        gamepad = valid ? new(device) : default;
        return valid;
    }
    public bool IsConnected => Device.IsConnected;
    public string Name => Device.Name;
    public bool StartedThisFrame(GamepadButton button) => Input.ReadDeviceControlEdge(Device, InputControlPath.Of(button), true);
    public bool CanceledThisFrame(GamepadButton button) => Input.ReadDeviceControlEdge(Device, InputControlPath.Of(button), false);
    public bool IsPressed(GamepadButton button) => Input.ReadDeviceControlValue(Device, InputControlPath.Of(button)).IsActuated;
    public float Axis(GamepadAxis axis) => Input.ReadDeviceControlValue(Device, InputControlPath.Of(axis)).TryGetAxis(out float value) ? value : 0;
    public Vector2 Stick(GamepadStick stick) => Input.ReadDeviceControlValue(Device, InputControlPath.Of(stick)).TryGetVector2(out var value) ? value : Vector2.Zero;
}

public enum GamepadButton
{
    South,
    East,
    North,
    West,
    LeftBumper,
    RightBumper,
    Select,
    Start,
    LeftStickPress,
    RightStickPress,
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
    Guide,
}

public enum GamepadAxis
{
    LeftStickX,
    LeftStickY,
    RightStickX,
    RightStickY,
    LeftTrigger,
    RightTrigger,
    DpadX,
    DpadY,
}
