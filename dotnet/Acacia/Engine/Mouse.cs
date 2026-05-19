using System.Numerics;
using System.Text;

namespace Acacia.Engine;

/// <summary>Mouse entry point for diagnostic and rebinding code.</summary>
public static class Mouse
{
    public static MouseDevice Current { get; } = new();
}

/// <summary>A mouse device handle.</summary>
public readonly struct MouseDevice
{
    public bool IsAvailable => NativeMethods.acacia_input_has_mouse() != 0;

    public bool StartedThisFrame(MouseButton button) => ReadButton(button, NativeMethods.acacia_input_mouse_is_down);

    public bool IsPressed(MouseButton button) => ReadButton(button, NativeMethods.acacia_input_mouse_is_held);

    public bool CanceledThisFrame(MouseButton button) => ReadButton(button, NativeMethods.acacia_input_mouse_is_up);

    private static unsafe bool ReadButton(MouseButton button, Func<IntPtr, int, byte> query)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(InputControlPath.Mouse(button));
        fixed (byte* ptr = bytes)
            return query((IntPtr)ptr, bytes.Length) != 0;
    }

    /// <summary>The current cursor position in screen coordinates.</summary>
    public Vector2 Position
    {
        get
        {
            unsafe
            {
                Vec2 v;
                NativeMethods.acacia_input_mouse_position((IntPtr)(&v));
                return new Vector2(v.X, v.Y);
            }
        }
    }

    /// <summary>The cursor movement delta since the last frame.</summary>
    public Vector2 Delta
    {
        get
        {
            unsafe
            {
                Vec2 v;
                NativeMethods.acacia_input_mouse_delta((IntPtr)(&v));
                return new Vector2(v.X, v.Y);
            }
        }
    }

    /// <summary>The scroll wheel delta since the last frame.</summary>
    public Vector2 ScrollDelta
    {
        get
        {
            unsafe
            {
                Vec2 v;
                NativeMethods.acacia_input_mouse_scroll_delta((IntPtr)(&v));
                return new Vector2(v.X, v.Y);
            }
        }
    }

    public bool IsLocked => NativeMethods.acacia_input_mouse_locked() != 0;

    public bool IsVisible => NativeMethods.acacia_input_mouse_visible() != 0;
}

public enum MouseButton
{
    Left,
    Right,
    Middle,
    Back,
    Forward,
}
