namespace Acacia.Engine.Zones;

public readonly record struct ZoneValue<T>(bool Overrides, T Value)
{
    public static ZoneValue<T> Inherit(T value) => new(false, value);

    public static ZoneValue<T> Set(T value) => new(true, value);

    public static ZoneValue<T> Default => Inherit(typeof(T) == typeof(string) ? (T)(object)string.Empty : default!);
}
