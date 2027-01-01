using System.Text;

namespace Acacia.Engine.Input;

/// <summary>A keyboard device handle.</summary>
public readonly struct KeyboardDevice
{
    public InputDevice Device => Input.FirstDevice(InputLayouts.Keyboard);

    /// <summary>
    /// The name the keyboard shows for <paramref name="key"/>; empty for <see cref="Key.None"/>.
    /// </summary>
    public string DisplayName(Key key) => key == Key.None ? "" : Device.DisplayName(InputControlPath.Of(key));

    private static readonly IReadOnlyDictionary<Key, byte[]> Names = Enum.GetValues<Key>()
        .ToDictionary(key => key, key => Encoding.UTF8.GetBytes(key.ToString()));
    public bool IsAvailable => ReadNativeBool(NativeMethods.acacia_input_has_keyboard(), nameof(IsAvailable));

    public bool StartedThisFrame(Key key) => ReadKey(key, NativeMethods.acacia_input_keyboard_is_down);

    public bool IsPressed(Key key) => ReadKey(key, NativeMethods.acacia_input_keyboard_is_held);

    public bool CanceledThisFrame(Key key) => ReadKey(key, NativeMethods.acacia_input_keyboard_is_up);

    private static unsafe bool ReadKey(Key key, Func<IntPtr, int, byte> query)
    {
        EnumGuards.ThrowIfUndefined(key, nameof(key));
        if (key == Key.None)
            return false;
        byte[] bytes = Names[key];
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
