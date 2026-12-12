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
        if (!IsDefined(value))
            throw new ArgumentOutOfRangeException(paramName, value, $"Unknown {typeof(TEnum).Name} value.");
    }

    /// <summary>
    /// Whether <paramref name="value"/> is one of the constants <typeparamref name="TEnum"/>
    /// declares, as <see cref="Enum.IsDefined{TEnum}(TEnum)"/> answers, without allocating.
    /// </summary>
    internal static bool IsDefined<TEnum>(TEnum value)
        where TEnum : struct, Enum =>
        Array.IndexOf(DefinedValues<TEnum>.All, value) >= 0;

    /// <summary>
    /// Looks <paramref name="name"/> up among the names <typeparamref name="TEnum"/> declares,
    /// case-sensitively, without allocating.
    /// </summary>
    internal static bool TryGetDeclared<TEnum>(string name, out TEnum value)
        where TEnum : struct, Enum =>
        DefinedValues<TEnum>.ByName.TryGetValue(name, out value);

    internal static void ThrowIfUndefinedFlags<TEnum>(TEnum value, TEnum validMask, string paramName)
        where TEnum : struct, Enum
    {
        ulong raw = Convert.ToUInt64(value);
        ulong mask = Convert.ToUInt64(validMask);
        if (raw == 0 || (raw & ~mask) != 0)
            throw new ArgumentOutOfRangeException(paramName, value, $"Unknown {typeof(TEnum).Name} flag value.");
    }

    // Enum.IsDefined looks the declared constants up in reflection data that the runtime holds
    // only weakly, so the first call after each garbage collection rebuilds that data and
    // allocates, on per-callback paths too. This table lives as long as the process.
    private static class DefinedValues<TEnum>
        where TEnum : struct, Enum
    {
        internal static readonly TEnum[] All = Enum.GetValues<TEnum>();

        internal static readonly Dictionary<string, TEnum> ByName = CreateByName();

        private static Dictionary<string, TEnum> CreateByName()
        {
            string[] names = Enum.GetNames<TEnum>();
            var byName = new Dictionary<string, TEnum>(names.Length, StringComparer.Ordinal);
            for (int i = 0; i < names.Length; i++)
                byName[names[i]] = Enum.Parse<TEnum>(names[i]);
            return byName;
        }
    }
}
