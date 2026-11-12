using System.Numerics;

namespace Acacia.Engine;

/// <summary>Mouse entry point for diagnostic and rebinding code.</summary>
public static class Mouse
{
    public static MouseDevice Current { get; } = new();
}

/// <summary>A mouse device handle.</summary>
public readonly struct MouseDevice
{
    public InputDevice Device => Input.FirstDevice(InputLayouts.Mouse);
    public bool IsAvailable => ReadNativeBool(NativeMethods.acacia_input_has_mouse(), nameof(IsAvailable));

    public bool StartedThisFrame(MouseButton button) => ReadButton(button, NativeMethods.acacia_input_mouse_is_down);

    public bool IsPressed(MouseButton button) => ReadButton(button, NativeMethods.acacia_input_mouse_is_held);

    public bool CanceledThisFrame(MouseButton button) => ReadButton(button, NativeMethods.acacia_input_mouse_is_up);

    private static unsafe bool ReadButton(MouseButton button, Func<IntPtr, int, byte> query)
    {
        EnumGuards.ThrowIfUndefined(button, nameof(button));
        ReadOnlySpan<byte> bytes = button switch
        {
            MouseButton.Left => "LeftButton"u8,
            MouseButton.Right => "RightButton"u8,
            MouseButton.Middle => "MiddleButton"u8,
            MouseButton.Back => "Button4"u8,
            MouseButton.Forward => "Button5"u8,
            _ => throw new ArgumentOutOfRangeException(nameof(button)),
        };
        fixed (byte* ptr = bytes)
        {
            byte value = query((IntPtr)ptr, bytes.Length);
            InputGuards.RequireBoolByte(value, nameof(value));
            return value != 0;
        }
    }

    /// <summary>The current cursor position in screen coordinates.</summary>
    public Vector2 Position
    {
        get => ReadVector(NativeMethods.acacia_input_mouse_position, nameof(Position));
    }

    /// <summary>The cursor movement delta since the last frame.</summary>
    public Vector2 Delta
    {
        get => ReadVector(NativeMethods.acacia_input_mouse_delta, nameof(Delta));
    }

    /// <summary>The scroll wheel delta since the last frame.</summary>
    public Vector2 ScrollDelta
    {
        get => ReadVector(NativeMethods.acacia_input_mouse_scroll_delta, nameof(ScrollDelta));
    }

    public bool IsLocked => ReadNativeBool(NativeMethods.acacia_input_mouse_locked(), nameof(IsLocked));

    public bool IsVisible => ReadNativeBool(NativeMethods.acacia_input_mouse_visible(), nameof(IsVisible));

    private static unsafe Vector2 ReadVector(Func<IntPtr, StatusCode> query, string name)
    {
        Vec2 raw;
        StatusCode status = query((IntPtr)(&raw));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe($"Mouse {name} read failed", status));

        var value = new Vector2(raw.X, raw.Y);
        RuntimeReferenceGuards.RequireFiniteComponents(value, name);
        return value;
    }

    private static bool ReadNativeBool(byte value, string name)
    {
        InputGuards.RequireBoolByte(value, name);
        return value != 0;
    }
}

public enum MouseButton
{
    Left,
    Right,
    Middle,
    Back,
    Forward,
}
