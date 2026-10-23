using System.Numerics;

namespace Acacia.Engine;

public static class Touchscreen
{
    public static TouchscreenDevice Current { get; } = new();
}

public readonly struct TouchscreenDevice
{
    public bool IsAvailable => NativeMethods.acacia_input_touchscreen_available() != 0;
    public InputDevice Device => Input.FirstDevice(InputLayouts.Touchscreen);
    public int TouchCount => NativeMethods.acacia_input_touch_count();

    public Touch GetTouch(int index)
    {
        if (index < 0 || !TryRead(index, out var touch)) throw new ArgumentOutOfRangeException(nameof(index));
        return touch;
    }

    public bool TryGetPrimary(out Touch touch) => TryRead(0, out touch);

    private static unsafe bool TryRead(int index, out Touch touch)
    {
        InputTouch value = default;
        byte found = NativeMethods.acacia_input_get_touch(index, (IntPtr)(&value));
        InputGuards.RequireBoolByte(found, nameof(found));
        touch = found == 0 ? default : new(value.FingerId, (TouchPhase)value.Phase,
            new(value.PositionX, value.PositionY), new(value.DeltaX, value.DeltaY), value.Pressure, value.Radius);
        return found != 0;
    }
}

public readonly record struct Touch(int FingerId, TouchPhase Phase, Vector2 Position, Vector2 Delta, float Pressure, float Radius);
public enum TouchPhase : byte { Began, Moved, Stationary, Ended, Canceled }
