#nullable enable

namespace Acacia.Engine.Animation2D;

/// <summary>A transform constraint of a 2D skeleton, by its position in the skeleton's list.</summary>
public readonly record struct TransformConstraintIndex(ushort Value)
{
    public static implicit operator TransformConstraintIndex(ushort value) => new(value);

    internal static bool TryFromNative(int value, out TransformConstraintIndex constraint)
    {
        constraint = default;
        if (value == -1)
            return false;
        if (value < 0 || value > ushort.MaxValue)
            throw new InvalidOperationException(
                $"Skeleton2D transform constraint index returned invalid value {value}."
            );
        constraint = new TransformConstraintIndex((ushort)value);
        return true;
    }
}
