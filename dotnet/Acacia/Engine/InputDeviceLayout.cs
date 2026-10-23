namespace Acacia.Engine;

public readonly struct InputDeviceLayout : IEquatable<InputDeviceLayout>
{
    internal InputDeviceLayout(uint id) => Id = id;
    internal uint Id { get; }
    internal static InputDeviceLayout FromName(string name) => new(InputNames.Parse(2, name));
    public bool IsValid => Id != 0;
    public string Name => InputNames.Read(Id);
    public InputDeviceLayout Base => new(NativeMethods.acacia_input_layout_base(Id));
    public bool Is(InputDeviceLayout layout) => NativeMethods.acacia_input_layout_is(Id, layout.Id) != 0;
    public bool Equals(InputDeviceLayout other) => Id == other.Id;
    public override bool Equals(object? other) => other is InputDeviceLayout layout && Equals(layout);
    public override int GetHashCode() => Id.GetHashCode();
    public static bool operator ==(InputDeviceLayout a, InputDeviceLayout b) => a.Equals(b);
    public static bool operator !=(InputDeviceLayout a, InputDeviceLayout b) => !a.Equals(b);
}

public static class InputLayouts
{
    public static InputDeviceLayout Keyboard => new(InputNames.Parse(2, "Keyboard"u8));
    public static InputDeviceLayout Mouse => new(InputNames.Parse(2, "Mouse"u8));
    public static InputDeviceLayout Gamepad => new(InputNames.Parse(2, "Gamepad"u8));
    public static InputDeviceLayout Touchscreen => new(InputNames.Parse(2, "TouchScreen"u8));
}
