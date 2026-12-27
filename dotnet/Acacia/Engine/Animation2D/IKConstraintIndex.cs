#nullable enable

namespace Acacia.Engine.Animation2D;

/// <summary>An IK constraint of a 2D skeleton, by its position in the skeleton's IK list.</summary>
public readonly record struct IKConstraintIndex(ushort Value)
{
    public static implicit operator IKConstraintIndex(ushort value) => new(value);

    internal static bool TryFromNative(int value, out IKConstraintIndex constraint)
    {
        constraint = default;
        if (value == -1)
            return false;
        if (value < 0 || value > ushort.MaxValue)
            throw new InvalidOperationException($"Skeleton2D IK constraint index returned invalid value {value}.");
        constraint = new IKConstraintIndex((ushort)value);
        return true;
    }
}
