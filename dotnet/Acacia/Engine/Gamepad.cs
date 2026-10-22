using System.Numerics;
using System.Text;

namespace Acacia.Engine;

/// <summary>Represents a single gamepad device.</summary>
public sealed class GamepadDevice
{
    private readonly int _index;

    internal GamepadDevice(int index)
    {
        if (index < 0)
            throw new ArgumentOutOfRangeException(nameof(index), index, "Gamepad index must be non-negative.");
        _index = index;
    }

    /// <summary>Whether this gamepad is currently connected.</summary>
    public bool IsConnected => ReadNativeBool(
        NativeMethods.acacia_input_gamepad_is_connected(RequireIndexInRange()),
        nameof(IsConnected));

    /// <summary>The human-readable name reported by the gamepad driver.</summary>
    public string Name
    {
        get
        {
            int len = NativeMethods.acacia_input_gamepad_name(RequireIndexInRange(), IntPtr.Zero, 0);
            if (len < 0)
                throw new InvalidOperationException("Gamepad name read failed.");
            if (len == 0)
                return string.Empty;

            var buf = new byte[len];
            unsafe
            {
                fixed (byte* ptr = buf)
                {
                    int required = NativeMethods.acacia_input_gamepad_name(_index, (IntPtr)ptr, buf.Length);
                    if (required != buf.Length)
                        throw new InvalidOperationException("Gamepad name read failed.");
                }
            }
            return InputGuards.StrictUtf8.GetString(buf);
        }
    }

    /// <summary>The detected model of this gamepad (e.g., Xbox, PlayStation, generic).</summary>
    public GamepadModel Model
    {
        get
        {
            GamepadModel model = NativeMethods.acacia_input_gamepad_model(RequireIndexInRange());
            InputGuards.RequireGamepadModel(model, nameof(Model));
            return model;
        }
    }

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

    public Vector2 Stick(GamepadStick stick) => stick switch
    {
        GamepadStick.Left => new Vector2(Axis(GamepadAxis.LeftStickX), Axis(GamepadAxis.LeftStickY)),
        GamepadStick.Right => new Vector2(Axis(GamepadAxis.RightStickX), Axis(GamepadAxis.RightStickY)),
        _ => throw new ArgumentOutOfRangeException(nameof(stick), stick, "Invalid gamepad stick."),
    };

    private unsafe bool ReadButton(GamepadButton button, Func<int, IntPtr, int, byte> query)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(InputControlPath.Gamepad(button));
        fixed (byte* ptr = bytes)
        {
            byte value = query(RequireIndexInRange(), (IntPtr)ptr, bytes.Length);
            InputGuards.RequireBoolByte(value, nameof(value));
            return value != 0;
        }
    }

    private unsafe float ReadAxis(string axis)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(axis);
        fixed (byte* ptr = bytes)
        {
            float value = NativeMethods.acacia_input_gamepad_axis(RequireIndexInRange(), (IntPtr)ptr, bytes.Length);
            InputGuards.RequireFinite(value, nameof(value));
            return value;
        }
    }

    private int RequireIndexInRange()
    {
        int count = Gamepads.Count;
        if (_index >= count)
            throw new InvalidOperationException($"Gamepad index {_index} is not connected.");
        return _index;
    }

    private static bool ReadNativeBool(byte value, string name)
    {
        InputGuards.RequireBoolByte(value, name);
        return value != 0;
    }
}

/// <summary>Provides access to connected gamepad devices by index.</summary>
public static class Gamepads
{
    /// <summary>The number of gamepads currently recognized by the input system.</summary>
    public static int Count
    {
        get
        {
            int count = NativeMethods.acacia_input_gamepad_count();
            if (count < 0)
                throw new InvalidOperationException("Gamepad count read failed.");
            return count;
        }
    }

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
    public static GamepadDevice Get(int index)
    {
        if (index < 0)
            throw new ArgumentOutOfRangeException(nameof(index), index, "Gamepad index must be non-negative.");
        if (index >= Count)
            throw new ArgumentOutOfRangeException(nameof(index), index, "Gamepad index must be less than Count.");
        return new GamepadDevice(index);
    }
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
