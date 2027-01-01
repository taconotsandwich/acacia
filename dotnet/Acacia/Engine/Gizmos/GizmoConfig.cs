#nullable enable

namespace Acacia.Engine.Gizmos;

/// <summary>Global and per-group configuration for runtime gizmo visibility and style scaling.</summary>
public static class GizmoConfig
{
    public static bool Enabled
    {
        get
        {
            unsafe
            {
                byte value = 0;
                NativeErrors.ThrowIfFailed(
                    NativeMethods.acacia_gizmos_get_enabled((IntPtr)(&value)),
                    "GizmoConfig.Enabled get failed"
                );
                return RuntimeReferenceGuards.ReadBoolByte(value, nameof(Enabled));
            }
        }
        set =>
            NativeErrors.ThrowIfFailed(
                NativeMethods.acacia_gizmos_set_enabled(value ? (byte)1 : (byte)0),
                "GizmoConfig.Enabled set failed"
            );
    }

    public static void SetGroupEnabled(GizmoGroup group, bool enabled)
    {
        NativeErrors.ThrowIfFailed(
            NativeMethods.acacia_gizmos_set_group_enabled(group.Value, enabled ? (byte)1 : (byte)0),
            "GizmoConfig.SetGroupEnabled failed"
        );
    }

    public static bool IsGroupEnabled(GizmoGroup group)
    {
        unsafe
        {
            byte value = 0;
            NativeErrors.ThrowIfFailed(
                NativeMethods.acacia_gizmos_get_group_enabled(group.Value, (IntPtr)(&value)),
                "GizmoConfig.IsGroupEnabled failed"
            );
            return RuntimeReferenceGuards.ReadBoolByte(value, nameof(IsGroupEnabled));
        }
    }

    /// <summary>
    /// Scale the line width and opacity of <paramref name="group"/> and, with
    /// <paramref name="depthOverride"/>, replace the depth mode of its gizmos.
    /// </summary>
    public static void SetGroupStyle(
        GizmoGroup group,
        float lineWidthScale,
        float opacity,
        GizmoDepthMode? depthOverride = null
    )
    {
        RuntimeReferenceGuards.RequirePositive(lineWidthScale, nameof(lineWidthScale));
        GizmoValidation.RequireUnitInterval(opacity, nameof(opacity));
        NativeErrors.ThrowIfFailed(
            NativeMethods.acacia_gizmos_set_group_style(
                group.Value,
                lineWidthScale,
                opacity,
                depthOverride?.Tag ?? -1,
                depthOverride?.OccludedAlpha ?? 1f
            ),
            "GizmoConfig.SetGroupStyle failed"
        );
    }

    public static void Clear()
    {
        NativeErrors.ThrowIfFailed(NativeMethods.acacia_gizmos_clear(), "GizmoConfig.Clear failed");
    }
}
