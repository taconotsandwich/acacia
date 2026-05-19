using System.Text;

namespace Acacia.Engine;

/// <summary>Represents a single gamepad device.</summary>
public sealed class GamepadDevice
{
    private readonly int _index;

    internal GamepadDevice(int index) => _index = index;

    /// <summary>Whether this gamepad is currently connected.</summary>
    public bool IsConnected => NativeMethods.acacia_input_gamepad_is_connected(_index) != 0;

    /// <summary>The human-readable name reported by the gamepad driver.</summary>
    public string Name
    {
        get
        {
            var buf = new byte[256];
            int len;
            unsafe
            {
                fixed (byte* ptr = buf)
                    len = NativeMethods.acacia_input_gamepad_name(_index, (IntPtr)ptr, buf.Length);
            }
            return len > 0 ? Encoding.UTF8.GetString(buf, 0, len) : string.Empty;
        }
    }

    /// <summary>The detected model of this gamepad (e.g., Xbox, PlayStation, generic).</summary>
    public GamepadModel Model => NativeMethods.acacia_input_gamepad_model(_index);

    public bool StartedThisFrame(GamepadButton button) =>
        ReadButton(button, NativeMethods.acacia_input_gamepad_is_down);

    public bool IsPressed(GamepadButton button) =>
        ReadButton(button, NativeMethods.acacia_input_gamepad_is_held);

    public bool CanceledThisFrame(GamepadButton button) =>
        ReadButton(button, NativeMethods.acacia_input_gamepad_is_up);

    public float Axis(GamepadAxis axis)
    {
        return ReadAxis(InputControlPath.Gamepad(axis));
    }

    private unsafe bool ReadButton(GamepadButton button, Func<int, IntPtr, int, byte> query)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(InputControlPath.Gamepad(button));
        fixed (byte* ptr = bytes)
            return query(_index, (IntPtr)ptr, bytes.Length) != 0;
    }

    private unsafe float ReadAxis(string axis)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(axis);
        fixed (byte* ptr = bytes)
            return NativeMethods.acacia_input_gamepad_axis(_index, (IntPtr)ptr, bytes.Length);
    }
}

/// <summary>Provides access to connected gamepad devices by index.</summary>
public static class Gamepads
{
    /// <summary>The number of gamepads currently recognized by the input system.</summary>
    public static int Count => NativeMethods.acacia_input_gamepad_count();

    public static IReadOnlyList<GamepadDevice> All
    {
        get
        {
            var devices = new GamepadDevice[Count];
            for (int i = 0; i < devices.Length; i++)
                devices[i] = new GamepadDevice(i);
            return devices;
        }
    }

    /// <summary>Returns a handle to the gamepad at the given index.</summary>
    public static GamepadDevice Get(int index) => new GamepadDevice(index);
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
