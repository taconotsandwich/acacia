#nullable enable
using System.Numerics;

namespace Acacia.Engine.Animation;

/// <summary>
/// Shared scalar, vector, weight, mask, and native-status validation helpers for 2D and 3D animation.
/// </summary>
internal static class AnimationGuards
{
    internal static void RequireFinite(float value, string name)
    {
        if (!float.IsFinite(value))
            throw new ArgumentOutOfRangeException(name, value, "Value must be finite.");
    }

    internal static void RequireFinite(Vector2 value, string name)
    {
        if (!float.IsFinite(value.X) || !float.IsFinite(value.Y))
            throw new ArgumentOutOfRangeException(name, value, "Vector components must be finite.");
    }

    internal static void RequireFinite(Vector3 value, string name)
    {
        if (!float.IsFinite(value.X) || !float.IsFinite(value.Y) || !float.IsFinite(value.Z))
            throw new ArgumentOutOfRangeException(name, value, "Vector components must be finite.");
    }

    internal static void RequireNonNegative(float value, string name)
    {
        RequireFinite(value, name);
        if (value < 0f)
            throw new ArgumentOutOfRangeException(name, value, "Value must be greater than or equal to zero.");
    }

    internal static void RequirePositive(float value, string name)
    {
        RequireFinite(value, name);
        if (value <= 0f)
            throw new ArgumentOutOfRangeException(name, value, "Value must be greater than zero.");
    }

    internal static void RequireWeight(float value, string name)
    {
        RequireFinite(value, name);
        if (value < 0f || value > 1f)
            throw new ArgumentOutOfRangeException(name, value, "Weight must be between zero and one.");
    }

    internal static void RequireBoneMask(BoneMask? mask, string name)
    {
        if (mask == null)
            return;

        ArgumentNullException.ThrowIfNull(mask.Weights);
        if (mask.Weights.Count == 0)
            throw new ArgumentException("Bone mask must contain at least one weight.", name);
        foreach (var weight in mask.Weights)
            RequireWeight(weight, name);
    }

    internal static void CheckStatus(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe($"Animation runtime operation failed ({status})")
            );
    }
}
