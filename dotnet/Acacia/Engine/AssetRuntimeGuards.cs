
namespace Acacia.Engine;

internal static class AssetRuntimeGuards
{
    internal static AssetState RequireState(AssetState value, string name)
    {
        if (!EnumGuards.IsDefined(value))
            throw new InvalidOperationException($"{name} returned unknown AssetState value {value}.");
        return value;
    }

    internal static AssetState RequireState(byte value, string name)
    {
        var state = (AssetState)value;
        if (!EnumGuards.IsDefined(state))
            throw new InvalidOperationException($"{name} returned unknown AssetState value {value}.");
        return state;
    }

    internal static float RequireProgress(float value, string name)
    {
        if (!float.IsFinite(value) || value < 0f || value > 1f)
            throw new InvalidOperationException($"{name} must be finite and in [0, 1].");
        return value;
    }

    internal static int RequireCount(int value, string name)
    {
        if (value < 0)
            throw new InvalidOperationException($"{name} must be non-negative.");
        return value;
    }

    internal static int RequireBool(int value, string name)
    {
        if (value is not (0 or 1))
            throw new InvalidOperationException($"{name} must be 0 or 1.");
        return value;
    }
}
