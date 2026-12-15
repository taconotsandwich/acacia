namespace Acacia.Engine;

internal static class AssetServerAssetInterop
{
    internal static int RequireNonNegative(int value, string message)
    {
        if (value < 0)
            throw new InvalidOperationException(message);
        return value;
    }

    internal static float RequireNonNegative(float value, string message)
    {
        if (!float.IsFinite(value) || value < 0f)
            throw new InvalidOperationException(message);
        return value;
    }

    internal static double RequireNonNegative(double value, string message)
    {
        if (!double.IsFinite(value) || value < 0.0)
            throw new InvalidOperationException(message);
        return value;
    }

    internal static int RequirePositive(int value, string message)
    {
        if (value <= 0)
            throw new InvalidOperationException(message);
        return value;
    }

    internal static float RequirePositive(float value, string message)
    {
        if (!float.IsFinite(value) || value <= 0f)
            throw new InvalidOperationException(message);
        return value;
    }

    internal static TEnum RequireDefined<TEnum>(int value, string message)
        where TEnum : struct, Enum
    {
        var typed = (TEnum)Enum.ToObject(typeof(TEnum), value);
        if (!EnumGuards.IsDefined(typed))
            throw new InvalidOperationException(message);
        return typed;
    }

    internal static unsafe string ReadUtf8(ulong handle, AssetTextReader reader, string message)
    {
        int len = reader(handle, IntPtr.Zero, 0);
        if (len < 0)
            throw new InvalidOperationException(message);
        if (len == 0)
            return string.Empty;

        byte[] bytes = new byte[len];
        fixed (byte* ptr = bytes)
        {
            int required = reader(handle, (IntPtr)ptr, bytes.Length);
            if (required != bytes.Length)
                throw new InvalidOperationException(message);
        }

        return RuntimeReferenceGuards.GetUtf8String(bytes);
    }
}
