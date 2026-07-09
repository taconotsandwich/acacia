#nullable enable

using System.Numerics;

namespace Acacia.Engine;

internal static class PhysicsGuards
{
    internal static void ThrowIfFailed(StatusCode status, string context)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(context, status));
    }

    internal static bool ReadBoolByte(byte value, string name)
    {
        if (value is 0)
            return false;
        if (value is 1)
            return true;
        throw new InvalidOperationException($"{name} returned invalid native boolean value {value}.");
    }

    internal static float RequireNonNegative(float value, string name) =>
        RuntimeReferenceGuards.RequireNonNegative(value, name);

    internal static float RequirePositive(float value, string name) =>
        RuntimeReferenceGuards.RequirePositive(value, name);

    internal static float RequireFinite(float value, string name) =>
        RuntimeReferenceGuards.RequireFinite(value, name);

    internal static Vector2 RequireFinite(Vector2 value, string name)
    {
        RuntimeReferenceGuards.RequireFinite(value, name);
        return value;
    }

    internal static Vector3 RequireFinite(Vector3 value, string name)
    {
        RuntimeReferenceGuards.RequireFinite(value, name);
        return value;
    }

    internal static Quaternion RequireFinite(Quaternion value, string name)
    {
        RuntimeReferenceGuards.RequireFinite(value, name);
        return value;
    }

    internal static Vector2 RequireNonZero(Vector2 value, string name)
    {
        RuntimeReferenceGuards.RequireFinite(value, name);
        float lengthSquared = value.LengthSquared();
        if (!float.IsFinite(lengthSquared) || lengthSquared <= 0f)
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be finite and must not be the zero vector.");
        return value;
    }

    internal static Vector3 RequireNonZero(Vector3 value, string name)
    {
        RuntimeReferenceGuards.RequireNonZero(value, name);
        return value;
    }

    internal static Vector2 RequirePositive(Vector2 value, string name)
    {
        RuntimeReferenceGuards.RequirePositive(value, name);
        return value;
    }

    internal static Vector3 RequirePositive(Vector3 value, string name)
    {
        RuntimeReferenceGuards.RequireFinite(value, name);
        if (value.X <= 0f || value.Y <= 0f || value.Z <= 0f)
            throw new ArgumentOutOfRangeException(name, value, $"{name} components must be greater than zero.");
        return value;
    }

    internal static void RequireFinite(ReadOnlySpan<float> values, string name)
    {
        for (int i = 0; i < values.Length; i++)
            RuntimeReferenceGuards.RequireFinite(values[i], $"{name}[{i}]");
    }

    internal static float NormalizeMaxDistance(float value, string name)
    {
        if (float.IsPositiveInfinity(value))
            return float.MaxValue;
        if (!float.IsFinite(value) || value < 0f)
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be finite and non-negative, or positive infinity.");
        return value;
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
    internal static BodyType RequireBodyType(BodyType value, string name) =>
        value is BodyType.Dynamic or BodyType.Kinematic or BodyType.Static
            ? value
            : throw new ArgumentOutOfRangeException(name, value, $"{name} is not a defined BodyType.");
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
    internal static QueryTriggerMode RequireQueryTriggerMode(QueryTriggerMode value, string name) =>
        value is QueryTriggerMode.UseGlobal or QueryTriggerMode.Ignore or QueryTriggerMode.Collide or QueryTriggerMode.Only
            ? value
            : throw new ArgumentOutOfRangeException(name, value, $"{name} is not a defined QueryTriggerMode.");
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D
    internal static QueryTriggerMode RequireQueryTriggerMode2D(QueryTriggerMode value, string name) =>
        value is QueryTriggerMode.UseGlobal or QueryTriggerMode.Ignore or QueryTriggerMode.Collide
            ? value
            : throw new ArgumentOutOfRangeException(name, value, $"{name} is not supported by Physics2D.");

    internal static Interpolation2D RequireInterpolation2D(Interpolation2D value, string name) =>
        value is Interpolation2D.None or Interpolation2D.Interpolate
            ? value
            : throw new ArgumentOutOfRangeException(name, value, $"{name} is not a defined Interpolation2D.");

    internal static ForceMode2D RequireForceMode2D(ForceMode2D value, string name) =>
        value is ForceMode2D.Force or ForceMode2D.Impulse
            ? value
            : throw new ArgumentOutOfRangeException(name, value, $"{name} is not a defined ForceMode2D.");
#endif

    internal static CombineMode RequireCombineMode(CombineMode value, string name) =>
        value is CombineMode.Average or CombineMode.Minimum or CombineMode.Maximum or CombineMode.Multiply
            ? value
            : throw new ArgumentOutOfRangeException(name, value, $"{name} is not a defined CombineMode.");
}
