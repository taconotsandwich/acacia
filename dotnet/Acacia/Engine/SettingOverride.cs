namespace Acacia.Engine;

public readonly record struct SettingOverride<T>(bool Overrides, T Value)
{
    public static SettingOverride<T> Inherit(T value) => new(false, value);

    public static SettingOverride<T> Set(T value) => new(true, value);

    public static SettingOverride<T> Default =>
        Inherit(typeof(T) == typeof(string) ? (T)(object)string.Empty : default!);
}
