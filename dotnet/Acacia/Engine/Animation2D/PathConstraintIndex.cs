#nullable enable

namespace Acacia.Engine.Animation2D;

/// <summary>A path constraint of a 2D skeleton, by its position in the skeleton's list.</summary>
public readonly record struct PathConstraintIndex(ushort Value)
{
    public static implicit operator PathConstraintIndex(ushort value) => new(value);

    internal static bool TryFromNative(int value, out PathConstraintIndex constraint)
    {
        constraint = default;
        if (value == -1)
            return false;
        if (value < 0 || value > ushort.MaxValue)
            throw new InvalidOperationException($"Skeleton2D path constraint index returned invalid value {value}.");
        constraint = new PathConstraintIndex((ushort)value);
        return true;
    }
}
