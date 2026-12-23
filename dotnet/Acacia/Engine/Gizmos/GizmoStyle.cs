#nullable enable

using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Gizmos;

/// <summary>Hierarchical drawing style applied by <see cref="Gizmos2D"/> and <see cref="Gizmos3D"/>.</summary>
public readonly record struct GizmoStyle
{
    public Color Color { get; init; }
    public float LineWidthPx { get; init; }
    public GizmoDepthMode DepthMode { get; init; }
    public GizmoLineStyle LineStyle { get; init; }
    public GizmoLineJoin Join { get; init; }
    public GizmoCap Cap { get; init; }
    public float DashPeriodPx { get; init; }
    public float DurationSeconds { get; init; }
    public float OccludedAlpha { get; init; }
    public GizmoGroup Group { get; init; }
    public RenderLayerMask LayerMask { get; init; }

    /// <summary>Default single-frame, 1.5px solid depth-tested gizmo style.</summary>
    public static GizmoStyle Default { get; } = new();

    public GizmoStyle()
    {
        Color = Color.White;
        LineWidthPx = 1.5f;
        DepthMode = GizmoDepthMode.DepthTested;
        LineStyle = GizmoLineStyle.Solid;
        Join = GizmoLineJoin.Miter;
        Cap = GizmoCap.None;
        DashPeriodPx = 12f;
        DurationSeconds = 0f;
        OccludedAlpha = 0.25f;
        Group = GizmoGroup.General;
        LayerMask = RenderLayerMask.All;
    }

    public GizmoStyle WithColor(Color color) => this with { Color = color };

    public GizmoStyle WithLineWidth(float lineWidthPx)
    {
        RuntimeReferenceGuards.RequirePositive(lineWidthPx, nameof(lineWidthPx));
        return this with { LineWidthPx = MathF.Max(lineWidthPx, 0.25f) };
    }

    public GizmoStyle WithDepthMode(GizmoDepthMode depthMode, float? occludedAlpha = null)
    {
        EnumGuards.ThrowIfUndefined(depthMode, nameof(depthMode));
        float resolvedAlpha = occludedAlpha ?? OccludedAlpha;
        GizmoValidation.RequireUnitInterval(resolvedAlpha, nameof(occludedAlpha));
        return this with { DepthMode = depthMode, OccludedAlpha = resolvedAlpha };
    }

    public GizmoStyle WithLineStyle(GizmoLineStyle lineStyle)
    {
        EnumGuards.ThrowIfUndefined(lineStyle, nameof(lineStyle));
        return this with { LineStyle = lineStyle };
    }

    public GizmoStyle WithJoin(GizmoLineJoin join)
    {
        EnumGuards.ThrowIfUndefined(join, nameof(join));
        return this with { Join = join };
    }

    public GizmoStyle WithCap(GizmoCap cap)
    {
        EnumGuards.ThrowIfUndefined(cap, nameof(cap));
        return this with { Cap = cap };
    }

    public GizmoStyle WithDashPeriod(float dashPeriodPx)
    {
        RuntimeReferenceGuards.RequirePositive(dashPeriodPx, nameof(dashPeriodPx));
        return this with { DashPeriodPx = MathF.Max(dashPeriodPx, 1f) };
    }

    public GizmoStyle WithDuration(float durationSeconds)
    {
        RuntimeReferenceGuards.RequireNonNegative(durationSeconds, nameof(durationSeconds));
        return this with { DurationSeconds = durationSeconds };
    }

    public GizmoStyle WithOccludedAlpha(float occludedAlpha)
    {
        GizmoValidation.RequireUnitInterval(occludedAlpha, nameof(occludedAlpha));
        return this with { OccludedAlpha = occludedAlpha };
    }

    public GizmoStyle WithGroup(GizmoGroup group) => this with { Group = group };

    public GizmoStyle WithLayerMask(RenderLayerMask layerMask) => this with { LayerMask = layerMask };
}
