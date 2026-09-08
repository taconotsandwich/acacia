#nullable enable
using System.Numerics;

namespace Acacia.Engine.Navigation;

internal static class NavigationGuards
{
    internal const int TruncatedCode = -1;

    internal static bool ReadBoolByte(byte value, string name)
    {
        if (value > 1)
            throw new InvalidOperationException(NativeErrors.Describe($"{name} returned invalid boolean byte {value}."));
        return value != 0;
    }

    internal static void RequireFinite(Vector3 value, string name)
    {
        if (!float.IsFinite(value.X) || !float.IsFinite(value.Y) || !float.IsFinite(value.Z))
            throw new ArgumentOutOfRangeException(name, value, "Vector components must be finite.");
    }

    internal static void RequireFinite(Vector2 value, string name)
    {
        if (!float.IsFinite(value.X) || !float.IsFinite(value.Y))
            throw new ArgumentOutOfRangeException(name, value, "Vector components must be finite.");
    }

    internal static void RequireFinite(float value, string name)
    {
        if (!float.IsFinite(value))
            throw new ArgumentOutOfRangeException(name, value, "Value must be finite.");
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

    internal static uint RequireAgentTypeId(int value, string name)
    {
        if (value < 0)
            throw new ArgumentOutOfRangeException(name, value, "Agent type id must be greater than or equal to zero.");
        return (uint)value;
    }

    internal static uint RequireAreaIndex(int value, string name)
    {
        if (value < 0 || value > byte.MaxValue)
            throw new ArgumentOutOfRangeException(name, value, $"Area index must be between 0 and {byte.MaxValue}.");
        return (uint)value;
    }

    internal static void RequireAreaCost(float cost, string name)
    {
        RequireNonNegative(cost, name);
    }

    internal static void RequireTriangleIndices(ReadOnlySpan<uint> indices, int vertexCount, string name)
    {
        if (indices.Length % 3 != 0)
            throw new ArgumentException("Triangle indices length must be a multiple of three.", name);
        for (int i = 0; i < indices.Length; i++)
        {
            if (indices[i] >= vertexCount)
                throw new ArgumentOutOfRangeException(name, indices[i], "Triangle index must reference an existing vertex.");
        }
    }

    internal static void RequireBakeSettings(FfiNavMeshBakeSettings settings, string name)
    {
        RequirePositive(settings.CellSize, name);
        RequirePositive(settings.CellHeight, name);
        RequireNonNegative(settings.MaxEdgeLength, name);
        RequireNonNegative(settings.MaxSimplificationError, name);
        if (settings.MaxVertsPerPoly < 3 || settings.MaxVertsPerPoly > 6)
            throw new ArgumentOutOfRangeException(name, settings.MaxVertsPerPoly, "MaxVertsPerPoly must be between 3 and 6.");
        RequireNonNegative(settings.DetailSampleDistance, name);
        RequireNonNegative(settings.DetailSampleMaxError, name);
        if (settings.TwoSidedSurfaces is not 0 and not 1)
            throw new ArgumentOutOfRangeException(name, settings.TwoSidedSurfaces, "TwoSidedSurfaces must be 0 or 1.");
    }
}
