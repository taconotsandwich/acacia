namespace Acacia.Engine.Input;

public readonly struct InputControlPath : IEquatable<InputControlPath>
{
    internal InputControlPath(uint id) => Id = id;

    internal uint Id { get; }
    public static InputControlPath None => default;
    public bool IsNone => Id == 0;
    public InputDeviceLayout Layout => InputDeviceLayout.FromName(InputNames.Read(Id, 1));
    public string ControlName => InputNames.Read(Id, 2);

    public override string ToString() => InputNames.Read(Id);

    public static bool TryParse(string text, out InputControlPath path)
    {
        path = new(InputNames.Parse(1, text));
        return !path.IsNone;
    }

    /// <summary>The key's path; <see cref="None"/> for <see cref="Key.None"/>.</summary>
    public static InputControlPath Of(Key key) => key == Key.None ? None : FromBytes(EnumPaths<Key>.Get(key));

    public static InputControlPath Of(MouseButton button)
    {
        EnumGuards.ThrowIfUndefined(button, nameof(button));
        return FromBytes(
            button switch
            {
                MouseButton.Left => "Mouse/LeftButton"u8,
                MouseButton.Right => "Mouse/RightButton"u8,
                MouseButton.Middle => "Mouse/MiddleButton"u8,
                MouseButton.Back => "Mouse/Button4"u8,
                MouseButton.Forward => "Mouse/Button5"u8,
                _ => throw new ArgumentOutOfRangeException(nameof(button)),
            }
        );
    }

    public static InputControlPath Of(GamepadButton button) => FromBytes(EnumPaths<GamepadButton>.Get(button));

    public static InputControlPath Of(GamepadAxis axis) => FromBytes(EnumPaths<GamepadAxis>.Get(axis));

    public static InputControlPath Of(GamepadStick stick)
    {
        EnumGuards.ThrowIfUndefined(stick, nameof(stick));
        return FromBytes(stick == GamepadStick.Left ? "Gamepad/LeftStick"u8 : "Gamepad/RightStick"u8);
    }

    public static InputControlPath Of(PenButton button)
    {
        EnumGuards.ThrowIfUndefined(button, nameof(button));
        return FromBytes(
            button switch
            {
                PenButton.Tip => "Pen/Tip"u8,
                PenButton.Eraser => "Pen/Eraser"u8,
                PenButton.FirstBarrel => "Pen/FirstBarrel"u8,
                PenButton.SecondBarrel => "Pen/SecondBarrel"u8,
                _ => throw new ArgumentOutOfRangeException(nameof(button)),
            }
        );
    }

    public static InputControlPath MousePosition => FromBytes("Mouse/Position"u8);
    public static InputControlPath MouseDelta => FromBytes("Mouse/Delta"u8);
    public static InputControlPath MouseScroll => FromBytes("Mouse/ScrollDelta"u8);

    private static InputControlPath FromBytes(ReadOnlySpan<byte> bytes) => new(InputNames.Parse(1, bytes));

    public bool Equals(InputControlPath other) => Id == other.Id;

    public override bool Equals(object? other) => other is InputControlPath path && Equals(path);

    public override int GetHashCode() => Id.GetHashCode();

    public static bool operator ==(InputControlPath a, InputControlPath b) => a.Equals(b);

    public static bool operator !=(InputControlPath a, InputControlPath b) => !a.Equals(b);

    private static class EnumPaths<T>
        where T : struct, Enum
    {
        private static readonly Dictionary<T, byte[]> Paths = Build(
            typeof(T) == typeof(Key) ? "Keyboard/" : "Gamepad/"
        );

        private static Dictionary<T, byte[]> Build(string prefix) =>
            Enum.GetValues<T>()
                .ToDictionary(value => value, value => RuntimeReferenceGuards.StrictUtf8.GetBytes(prefix + value));

        internal static byte[] Get(T value)
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            return Paths[value];
        }
    }
}
