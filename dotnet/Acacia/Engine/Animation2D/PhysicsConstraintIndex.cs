#nullable enable

namespace Acacia.Engine.Animation2D;

/// <summary>A physics constraint of a 2D skeleton, by its position in the skeleton's list.</summary>
public readonly record struct PhysicsConstraintIndex(ushort Value)
{
    public static implicit operator PhysicsConstraintIndex(ushort value) => new(value);

    internal static bool TryFromNative(int value, out PhysicsConstraintIndex constraint)
    {
        constraint = default;
        if (value == -1)
            return false;
        if (value < 0 || value > ushort.MaxValue)
            throw new InvalidOperationException($"Skeleton2D physics constraint index returned invalid value {value}.");
        constraint = new PhysicsConstraintIndex((ushort)value);
        return true;
    }
}
