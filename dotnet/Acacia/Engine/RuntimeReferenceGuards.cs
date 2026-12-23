#nullable enable

using System.Numerics;
using System.Text;

namespace Acacia.Engine;

internal static class RuntimeReferenceGuards
{
    internal static readonly Encoding StrictUtf8 = new UTF8Encoding(false, true);

    internal static void RequireName(string? value, string name)
    {
        if (value is null)
            throw new ArgumentNullException(name);
        if (string.IsNullOrWhiteSpace(value))
            throw new ArgumentException($"{name} must not be empty.", name);
    }

    internal static void RequireAssetId(AssetId id, string name)
    {
        if (id.IsEmpty)
            throw new ArgumentException(
                $"{name} must not be empty. Use AssetId.Empty only for explicit empty references.",
                name
            );
    }

    internal static void RequireNodeId(NodeId id, string name)
    {
        if (id.IsEmpty)
            throw new ArgumentException(
                $"{name} must not be empty. Use NodeId.Empty only for explicit empty references.",
                name
            );
    }

    internal static TimeSpan RequireNonNegativeDelay(TimeSpan delay, string name)
    {
        if (delay < TimeSpan.Zero)
            throw new ArgumentOutOfRangeException(name, delay, $"{name} must be non-negative.");
        return delay;
    }

    internal static void RequireNodePose(NodePose2D pose, string name)
    {
        RequireFinite(pose.Position, $"{name}.{nameof(NodePose2D.Position)}");
        RequireFinite(pose.Rotation, $"{name}.{nameof(NodePose2D.Rotation)}");
        RequireFinite(pose.Scale, $"{name}.{nameof(NodePose2D.Scale)}");
    }

    internal static void RequireNodePose(NodePose3D pose, string name)
    {
        RequireFinite(pose.Position, $"{name}.{nameof(NodePose3D.Position)}");
        RequireFinite(pose.Rotation, $"{name}.{nameof(NodePose3D.Rotation)}");
        RequireFinite(pose.Scale, $"{name}.{nameof(NodePose3D.Scale)}");
    }

    internal static float RequireFinite(float value, string name)
    {
        if (!float.IsFinite(value))
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be finite.");
        return value;
    }

    internal static double RequireFinite(double value, string name)
    {
        if (!double.IsFinite(value))
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be finite.");
        return value;
    }

    internal static float RequirePositive(float value, string name)
    {
        if (!float.IsFinite(value) || value <= 0f)
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be finite and greater than zero.");
        return value;
    }

    internal static float RequireNonNegative(float value, string name)
    {
        if (!float.IsFinite(value) || value < 0f)
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be finite and non-negative.");
        return value;
    }

    internal static double RequireNonNegative(double value, string name)
    {
        if (!double.IsFinite(value) || value < 0.0)
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be finite and non-negative.");
        return value;
    }

    internal static float RequireUnitInterval(float value, string name)
    {
        if (!float.IsFinite(value) || value < 0f || value > 1f)
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be finite and in [0, 1].");
        return value;
    }

    internal static void RequireFinite(Vector2 value, string name)
    {
        if (!float.IsFinite(value.X) || !float.IsFinite(value.Y))
            throw new ArgumentOutOfRangeException(name, value, $"{name} must contain only finite values.");
    }

    internal static void RequireFinite(Vector3 value, string name)
    {
        if (!float.IsFinite(value.X) || !float.IsFinite(value.Y) || !float.IsFinite(value.Z))
            throw new ArgumentOutOfRangeException(name, value, $"{name} must contain only finite values.");
    }

    internal static void RequireFinite(Vector4 value, string name)
    {
        if (
            !float.IsFinite(value.X)
            || !float.IsFinite(value.Y)
            || !float.IsFinite(value.Z)
            || !float.IsFinite(value.W)
        )
            throw new ArgumentOutOfRangeException(name, value, $"{name} must contain only finite values.");
    }

    internal static void RequireFinite(Quaternion value, string name)
    {
        if (
            !float.IsFinite(value.X)
            || !float.IsFinite(value.Y)
            || !float.IsFinite(value.Z)
            || !float.IsFinite(value.W)
        )
            throw new ArgumentOutOfRangeException(name, value, $"{name} must contain only finite values.");
        float lengthSquared = value.X * value.X + value.Y * value.Y + value.Z * value.Z + value.W * value.W;
        if (!float.IsFinite(lengthSquared) || lengthSquared <= 0f)
            throw new ArgumentOutOfRangeException(
                name,
                value,
                $"{name} must be finite and must not be the zero quaternion."
            );
    }

    internal static void RequireFiniteComponents(Vector2 value, string name) => RequireFinite(value, name);

    internal static void RequireFiniteComponents(Vector3 value, string name) => RequireFinite(value, name);

    internal static void RequireFiniteUnitColor(Vector4 value, string name)
    {
        RequireFinite(value, name);
        if (
            value.X < 0f
            || value.X > 1f
            || value.Y < 0f
            || value.Y > 1f
            || value.Z < 0f
            || value.Z > 1f
            || value.W < 0f
            || value.W > 1f
        )
        {
            throw new ArgumentOutOfRangeException(name, value, $"{name} components must be in [0, 1].");
        }
    }

    internal static void RequirePositive(Vector2 value, string name)
    {
        RequireFinite(value, name);
        if (value.X <= 0f || value.Y <= 0f)
            throw new ArgumentOutOfRangeException(name, value, $"{name} components must be greater than zero.");
    }

    internal static void RequireNonNegative(Vector3 value, string name)
    {
        RequireFinite(value, name);
        if (value.X < 0f || value.Y < 0f || value.Z < 0f)
            throw new ArgumentOutOfRangeException(name, value, $"{name} components must be non-negative.");
    }

    internal static void RequireUnitInterval(Vector3 value, string name)
    {
        RequireFinite(value, name);
        if (value.X < 0f || value.X > 1f || value.Y < 0f || value.Y > 1f || value.Z < 0f || value.Z > 1f)
            throw new ArgumentOutOfRangeException(name, value, $"{name} components must be in [0, 1].");
    }

    internal static void RequireNonZero(Vector2 value, string name)
    {
        RequireFinite(value, name);
        float lengthSquared = value.LengthSquared();
        if (!float.IsFinite(lengthSquared) || lengthSquared <= 0f)
            throw new ArgumentOutOfRangeException(
                name,
                value,
                $"{name} must be finite and must not be the zero vector."
            );
    }

    internal static void RequireNonZero(Vector3 value, string name)
    {
        RequireFinite(value, name);
        float lengthSquared = value.LengthSquared();
        if (!float.IsFinite(lengthSquared) || lengthSquared <= 0f)
            throw new ArgumentOutOfRangeException(
                name,
                value,
                $"{name} must be finite and must not be the zero vector."
            );
    }

    internal static string[] RequirePathSegments(NodePath path, string name, bool allowSelf)
    {
        string? value = path.Value;
        if (value is null)
            throw new ArgumentException(
                $"{name} must not be default. Use NodePath.This for self-relative lookups.",
                name
            );

        if (allowSelf && string.Equals(value, NodePath.SelfSegment, StringComparison.Ordinal))
            return Array.Empty<string>();
        if (!allowSelf && string.Equals(value, NodePath.SelfSegment, StringComparison.Ordinal))
            throw new ArgumentException($"{name} must be an absolute node path, not NodePath.This.", name);

        RequirePathText(value, name);
        return value.Split('/');
    }

    internal static bool ReadBoolByte(byte value, string name)
    {
        if (value is 0)
            return false;
        if (value is 1)
            return true;
        throw new InvalidOperationException($"{name} returned invalid native boolean value {value}.");
    }

    internal static void RequirePathText(string? value, string name)
    {
        RequireName(value, name);
        string path = value!;
        if (string.Equals(path, NodePath.SelfSegment, StringComparison.Ordinal))
            return;

        if (path.StartsWith("/", StringComparison.Ordinal) || path.EndsWith("/", StringComparison.Ordinal))
            throw new ArgumentException($"{name} must not start or end with '/'.", name);
        if (path.Contains("//", StringComparison.Ordinal))
            throw new ArgumentException($"{name} must not contain empty path segments.", name);

        foreach (string segment in path.Split('/'))
        {
            RequireName(segment, name);
            if (string.Equals(segment, NodePath.SelfSegment, StringComparison.Ordinal))
                throw new ArgumentException($"{name} must not contain self path segments.", name);
        }
    }

    internal static byte[] GetUtf8Bytes(string value, string name)
    {
        RequireName(value, name);
        return StrictUtf8.GetBytes(value);
    }

    internal static string GetUtf8String(ReadOnlySpan<byte> bytes) => StrictUtf8.GetString(bytes);
}
