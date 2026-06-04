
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
            throw new ArgumentException($"{name} must not be empty. Use AssetId.Empty only for explicit empty references.", name);
    }

    internal static void RequireNodeId(NodeId id, string name)
    {
        if (id.IsEmpty)
            throw new ArgumentException($"{name} must not be empty. Use NodeId.Empty only for explicit empty references.", name);
    }

    internal static TimeSpan RequireNonNegativeDelay(TimeSpan delay, string name)
    {
        if (delay < TimeSpan.Zero)
            throw new ArgumentOutOfRangeException(name, delay, $"{name} must be non-negative.");
        return delay;
    }

    internal static void RequireNodePose(NodePose pose, string name)
    {
        RequireFinite(pose.Position, $"{name}.{nameof(NodePose.Position)}");
        RequireFinite(pose.Rotation, $"{name}.{nameof(NodePose.Rotation)}");
        RequireFinite(pose.Scale, $"{name}.{nameof(NodePose.Scale)}");
    }

    internal static void RequireFinite(Vector3 value, string name)
    {
        if (!float.IsFinite(value.X) || !float.IsFinite(value.Y) || !float.IsFinite(value.Z))
            throw new ArgumentOutOfRangeException(name, value, $"{name} must contain only finite values.");
    }

    internal static void RequireFinite(Quaternion value, string name)
    {
        if (!float.IsFinite(value.X) || !float.IsFinite(value.Y) || !float.IsFinite(value.Z) || !float.IsFinite(value.W))
            throw new ArgumentOutOfRangeException(name, value, $"{name} must contain only finite values.");
        float lengthSquared = value.X * value.X + value.Y * value.Y + value.Z * value.Z + value.W * value.W;
        if (lengthSquared <= 0f)
            throw new ArgumentOutOfRangeException(name, value, $"{name} must not be the zero quaternion.");
    }

    internal static string[] RequirePathSegments(NodePath path, string name, bool allowSelf)
    {
        string? value = path.Value;
        if (value is null)
            throw new ArgumentException($"{name} must not be default. Use NodePath.Self for self-relative lookups.", name);

        if (allowSelf && string.Equals(value, NodePath.SelfSegment, StringComparison.Ordinal))
            return Array.Empty<string>();
        if (!allowSelf && string.Equals(value, NodePath.SelfSegment, StringComparison.Ordinal))
            throw new ArgumentException($"{name} must be an absolute node path, not NodePath.Self.", name);

        RequirePathText(value, name);
        return value.Split('/');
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

    internal static string GetUtf8String(ReadOnlySpan<byte> bytes) =>
        StrictUtf8.GetString(bytes);
}
