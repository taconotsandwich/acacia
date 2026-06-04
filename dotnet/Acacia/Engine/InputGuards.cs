#nullable enable

using System.Numerics;
using System.Text;

namespace Acacia.Engine;

internal static class InputGuards
{
    internal static readonly Encoding StrictUtf8 = new UTF8Encoding(false, true);

    internal static void RequireActionPath(string? value, string name)
    {
        if (string.IsNullOrWhiteSpace(value))
            throw new ArgumentException("Input action path must not be empty.", name);
    }

    internal static void RequireName(string? value, string name)
    {
        if (string.IsNullOrWhiteSpace(value))
            throw new ArgumentException($"{name} must not be empty.", name);
    }

    internal static void RequireContextMapName(string? value, string name)
    {
        RequireName(value, name);
        if (value!.Contains(',', StringComparison.Ordinal))
            throw new ArgumentException("Input context map names must not contain ','.", name);
    }

    internal static void RequireFinite(float value, string name)
    {
        if (!float.IsFinite(value))
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be finite.");
    }

    internal static void RequireFinite(double value, string name)
    {
        if (!double.IsFinite(value))
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be finite.");
    }

    internal static void RequireFinite(Vector2 value, string name)
    {
        if (!float.IsFinite(value.X) || !float.IsFinite(value.Y))
            throw new ArgumentOutOfRangeException(name, value, $"{name} must contain only finite components.");
    }

    internal static void RequireFinite(Vector3 value, string name)
    {
        if (!float.IsFinite(value.X) || !float.IsFinite(value.Y) || !float.IsFinite(value.Z))
            throw new ArgumentOutOfRangeException(name, value, $"{name} must contain only finite components.");
    }

    internal static void RequireFinite(Quaternion value, string name)
    {
        if (!float.IsFinite(value.X) ||
            !float.IsFinite(value.Y) ||
            !float.IsFinite(value.Z) ||
            !float.IsFinite(value.W))
        {
            throw new ArgumentOutOfRangeException(name, value, $"{name} must contain only finite components.");
        }

        float lengthSquared = value.X * value.X + value.Y * value.Y + value.Z * value.Z + value.W * value.W;
        if (!float.IsFinite(lengthSquared) || lengthSquared <= 0f)
            throw new ArgumentOutOfRangeException(name, value, $"{name} must not be the zero quaternion.");
    }

    internal static void RequireButtonFloat(float value, string name)
    {
        RequireFinite(value, name);
        if (value is not (0f or 1f))
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be 0 or 1 for a button value.");
    }

    internal static void RequireFinite(InputPose value, string name)
    {
        RequireFinite(value.Position, $"{name}.{nameof(InputPose.Position)}");
        RequireFinite(value.Rotation, $"{name}.{nameof(InputPose.Rotation)}");
    }

    internal static double RequireWindow(TimeSpan value, string name)
    {
        if (value < TimeSpan.Zero)
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be non-negative.");

        double seconds = value.TotalSeconds;
        RequireFinite(seconds, name);
        return seconds;
    }

    internal static void RequireValueKind(InputValueKind value, string name) =>
        EnumGuards.ThrowIfUndefined(value, name);

    internal static void RequireBindingKind(InputControlBindingKind value, string name) =>
        EnumGuards.ThrowIfUndefined(value, name);

    internal static void RequireActionPhase(ActionPhase value, string name) =>
        EnumGuards.ThrowIfUndefined(value, name);

    internal static void RequireGamepadModel(GamepadModel value, string name) =>
        EnumGuards.ThrowIfUndefined(value, name);

    internal static void RequireBoolByte(byte value, string name)
    {
        if (value > 1)
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be 0 or 1.");
    }

    internal static void RequireCustomSchema(ulong typeId, ulong schemaHash, string name)
    {
        if (typeId == 0UL)
            throw new ArgumentOutOfRangeException($"{name}.typeId", typeId, "Custom input value type id must be non-zero.");
        if (schemaHash == 0UL)
            throw new ArgumentOutOfRangeException($"{name}.schemaHash", schemaHash, "Custom input value schema hash must be non-zero.");
    }
}
