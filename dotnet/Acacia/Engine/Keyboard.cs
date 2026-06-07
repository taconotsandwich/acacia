using System.Text;

namespace Acacia.Engine;

/// <summary>Keyboard entry point for diagnostic and rebinding code.</summary>
public static class Keyboard
{
    public static KeyboardDevice Current { get; } = new();
}

/// <summary>A keyboard device handle.</summary>
public readonly struct KeyboardDevice
{
    public bool IsAvailable => ReadNativeBool(NativeMethods.acacia_input_has_keyboard(), nameof(IsAvailable));

    public bool StartedThisFrame(Key key) => ReadKey(key, NativeMethods.acacia_input_keyboard_is_down);

    public bool IsPressed(Key key) => ReadKey(key, NativeMethods.acacia_input_keyboard_is_held);

    public bool CanceledThisFrame(Key key) => ReadKey(key, NativeMethods.acacia_input_keyboard_is_up);

    private static unsafe bool ReadKey(Key key, Func<IntPtr, int, byte> query)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(InputControlPath.Keyboard(key));
        fixed (byte* ptr = bytes)
        {
            byte value = query((IntPtr)ptr, bytes.Length);
            InputGuards.RequireBoolByte(value, nameof(value));
            return value != 0;
        }
    }

    private static bool ReadNativeBool(byte value, string name)
    {
        InputGuards.RequireBoolByte(value, name);
        return value != 0;
    }
}

public enum Key
{
    Space,
    Enter,
    Escape,
    Tab,
    Backspace,
    LeftShift,
    RightShift,
    LeftCtrl,
    RightCtrl,
    LeftAlt,
    RightAlt,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
    Alpha0,
    Alpha1,
    Alpha2,
    Alpha3,
    Alpha4,
    Alpha5,
    Alpha6,
    Alpha7,
    Alpha8,
    Alpha9,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    CapsLock,
    Comma,
    Period,
    Slash,
    Semicolon,
    Quote,
    LeftBracket,
    RightBracket,
    Backslash,
    Minus,
    Equals,
    BackQuote,
}
