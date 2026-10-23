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

    /// <summary>Ordered UTF-8 text input received by the keyboard this frame.</summary>
    public unsafe string ReadText()
    {
        int required = NativeMethods.acacia_input_keyboard_text(IntPtr.Zero, 0);
        if (required <= 0)
            return string.Empty;

        byte[] buffer = new byte[required];
        fixed (byte* ptr = buffer)
        {
            int writtenRequired = NativeMethods.acacia_input_keyboard_text((IntPtr)ptr, buffer.Length);
            int byteCount = Math.Min(buffer.Length, Math.Max(0, writtenRequired));
            return InputGuards.StrictUtf8.GetString(buffer, 0, byteCount);
        }
    }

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

/// <summary>
/// A physical key, named by its W3C <c>KeyboardEvent.code</c>: <see cref="Key.KeyW"/> is the
/// key a US layout prints W on, wherever the active layout puts W.
/// </summary>
public enum Key
{
    Backquote,
    Backslash,
    BracketLeft,
    BracketRight,
    Comma,
    Digit0,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    Equal,
    IntlBackslash,
    IntlRo,
    IntlYen,
    KeyA,
    KeyB,
    KeyC,
    KeyD,
    KeyE,
    KeyF,
    KeyG,
    KeyH,
    KeyI,
    KeyJ,
    KeyK,
    KeyL,
    KeyM,
    KeyN,
    KeyO,
    KeyP,
    KeyQ,
    KeyR,
    KeyS,
    KeyT,
    KeyU,
    KeyV,
    KeyW,
    KeyX,
    KeyY,
    KeyZ,
    Minus,
    Period,
    Quote,
    Semicolon,
    Slash,
    AltLeft,
    AltRight,
    Backspace,
    CapsLock,
    ContextMenu,
    ControlLeft,
    ControlRight,
    Enter,
    MetaLeft,
    MetaRight,
    ShiftLeft,
    ShiftRight,
    Space,
    Tab,
    Convert,
    KanaMode,
    Lang1,
    Lang2,
    Lang3,
    Lang4,
    Lang5,
    NonConvert,
    Delete,
    End,
    Help,
    Home,
    Insert,
    PageDown,
    PageUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    NumLock,
    Numpad0,
    Numpad1,
    Numpad2,
    Numpad3,
    Numpad4,
    Numpad5,
    Numpad6,
    Numpad7,
    Numpad8,
    Numpad9,
    NumpadAdd,
    NumpadBackspace,
    NumpadClear,
    NumpadClearEntry,
    NumpadComma,
    NumpadDecimal,
    NumpadDivide,
    NumpadEnter,
    NumpadEqual,
    NumpadHash,
    NumpadMemoryAdd,
    NumpadMemoryClear,
    NumpadMemoryRecall,
    NumpadMemoryStore,
    NumpadMemorySubtract,
    NumpadMultiply,
    NumpadParenLeft,
    NumpadParenRight,
    NumpadStar,
    NumpadSubtract,
    Escape,
    Fn,
    FnLock,
    PrintScreen,
    ScrollLock,
    Pause,
    BrowserBack,
    BrowserFavorites,
    BrowserForward,
    BrowserHome,
    BrowserRefresh,
    BrowserSearch,
    BrowserStop,
    Eject,
    LaunchApp1,
    LaunchApp2,
    LaunchMail,
    MediaPlayPause,
    MediaSelect,
    MediaStop,
    MediaTrackNext,
    MediaTrackPrevious,
    Power,
    Sleep,
    AudioVolumeDown,
    AudioVolumeMute,
    AudioVolumeUp,
    WakeUp,
    Super,
    Hyper,
    Turbo,
    Abort,
    Resume,
    Suspend,
    Again,
    Copy,
    Cut,
    Find,
    Open,
    Paste,
    Props,
    Select,
    Undo,
    Hiragana,
    Katakana,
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
    F13,
    F14,
    F15,
    F16,
    F17,
    F18,
    F19,
    F20,
    F21,
    F22,
    F23,
    F24,
    F25,
    F26,
    F27,
    F28,
    F29,
    F30,
    F31,
    F32,
    F33,
    F34,
    F35,
}
