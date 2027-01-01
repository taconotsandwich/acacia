#nullable enable

using System.Numerics;
using Acacia.Engine.Input;

namespace Acacia.Engine;

internal static class InputGuards
{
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

    internal static void RequireFinite(Quaternion value, string name) =>
        RuntimeReferenceGuards.RequireFinite(value, name);

    internal static void RequireButtonFloat(float value, string name)
    {
        RuntimeReferenceGuards.RequireFinite(value, name);
        if (value is not (0f or 1f))
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be 0 or 1 for a button value.");
    }

    internal static void RequireFinite(InputPose value, string name)
    {
        RuntimeReferenceGuards.RequireFiniteComponents(value.Position, $"{name}.{nameof(InputPose.Position)}");
        RequireFinite(value.Rotation, $"{name}.{nameof(InputPose.Rotation)}");
    }

    /// <summary>A span of time: finite and zero or more seconds.</summary>
    internal static double RequireSeconds(double value, string name)
    {
        RuntimeReferenceGuards.RequireFinite(value, name);
        ArgumentOutOfRangeException.ThrowIfNegative(value, name);
        return value;
    }

    internal static void RequireValueKind(InputValueKind value, string name) =>
        EnumGuards.ThrowIfUndefined(value, name);

    internal static void RequireBindingKind(InputControlBindingKind value, string name) =>
        EnumGuards.ThrowIfUndefined(value, name);

    internal static void RequireActionPhase(ActionPhase value, string name) => EnumGuards.ThrowIfUndefined(value, name);

    internal static void RequireGesturePhase(GesturePhase value, string name) =>
        EnumGuards.ThrowIfUndefined(value, name);

    internal static void RequireBoolByte(byte value, string name)
    {
        if (value > 1)
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be 0 or 1.");
    }

    internal static void RequireCustomSchema(ulong typeId, ulong schemaHash, string name)
    {
        if (typeId == 0UL)
            throw new ArgumentOutOfRangeException(
                $"{name}.typeId",
                typeId,
                "Custom input value type id must be non-zero."
            );
        if (schemaHash == 0UL)
            throw new ArgumentOutOfRangeException(
                $"{name}.schemaHash",
                schemaHash,
                "Custom input value schema hash must be non-zero."
            );
    }
}
