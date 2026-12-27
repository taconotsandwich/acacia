#nullable enable

namespace Acacia.Engine.Animation2D;

/// <summary>A slot of a 2D skeleton, by its position in the skeleton's slot list.</summary>
public readonly record struct SlotIndex(ushort Value)
{
    public static implicit operator SlotIndex(ushort value) => new(value);

    internal static bool TryFromNative(int value, out SlotIndex slot)
    {
        slot = default;
        if (value == -1)
            return false;
        if (value < 0 || value > ushort.MaxValue)
            throw new InvalidOperationException($"Skeleton2D slot index returned invalid value {value}.");
        slot = new SlotIndex((ushort)value);
        return true;
    }
}
