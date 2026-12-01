namespace Acacia.Engine;

internal static class EnumGuards
{
    internal static TEnum RequireDefined<TEnum>(TEnum value, string paramName)
        where TEnum : struct, Enum
    {
        ThrowIfUndefined(value, paramName);
        return value;
    }

    internal static void ThrowIfUndefined<TEnum>(TEnum value, string paramName)
        where TEnum : struct, Enum
    {
        if (!Enum.IsDefined(value))
            throw new ArgumentOutOfRangeException(paramName, value, $"Unknown {typeof(TEnum).Name} value.");
    }

    internal static void ThrowIfUndefinedFlags<TEnum>(TEnum value, TEnum validMask, string paramName)
        where TEnum : struct, Enum
    {
        ulong raw = Convert.ToUInt64(value);
        ulong mask = Convert.ToUInt64(validMask);
        if (raw == 0 || (raw & ~mask) != 0)
            throw new ArgumentOutOfRangeException(paramName, value, $"Unknown {typeof(TEnum).Name} flag value.");
    }
}
