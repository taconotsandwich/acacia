#nullable enable

namespace Acacia.Engine.Gizmos;

internal static class GizmoValidation
{
    internal static void RequireUnitInterval(float value, string paramName)
    {
        RuntimeReferenceGuards.RequireFinite(value, paramName);
        if (value is < 0f or > 1f)
            throw new ArgumentOutOfRangeException(paramName, value, $"{paramName} must be in [0, 1].");
    }
}
