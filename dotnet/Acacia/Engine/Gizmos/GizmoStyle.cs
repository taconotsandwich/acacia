#nullable enable

using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Gizmos;

/// <summary>
/// Hierarchical drawing style applied by <see cref="Gizmos2D"/> and <see cref="Gizmos3D"/>. Every
/// value left unset, in <c>default(GizmoStyle)</c> too, is the one <see cref="Default"/> has.
/// </summary>
public readonly record struct GizmoStyle
{
    private readonly Color? _color;
    private readonly float? _lineWidthPx;
    private readonly float? _dashPeriodPx;
    private readonly RenderLayerMask? _layerMask;

    /// <summary>Multiplies the color of each shape; white unless set.</summary>
    public Color Color
    {
        get => _color ?? Color.White;
        init => _color = value;
    }

    /// <summary>Line width in screen pixels; 1.5 unless set.</summary>
    public float LineWidthPx
    {
        get => _lineWidthPx ?? 1.5f;
        init => _lineWidthPx = value;
    }

    /// <summary>How the scene's depth hides the shapes.</summary>
    public GizmoDepthMode DepthMode { get; init; }

    public GizmoLineStyle LineStyle { get; init; }
    public GizmoLineJoin Join { get; init; }
    public GizmoCap Cap { get; init; }

    /// <summary>Length of one dash and its gap in screen pixels; 12 unless set.</summary>
    public float DashPeriodPx
    {
        get => _dashPeriodPx ?? 12f;
        init => _dashPeriodPx = value;
    }

    /// <summary>How long the shapes stay, in seconds; 0 draws them for one frame.</summary>
    public float DurationSeconds { get; init; }

    public GizmoGroup Group { get; init; }

    /// <summary>The render layers the shapes are on; all of them unless set.</summary>
    public RenderLayerMask LayerMask
    {
        get => _layerMask ?? RenderLayerMask.All;
        init => _layerMask = value;
    }

    /// <summary>White single-frame, 1.5px solid depth-tested lines on every layer.</summary>
    public static GizmoStyle Default => default;

    public bool Equals(GizmoStyle other) =>
        Color == other.Color
        && LineWidthPx.Equals(other.LineWidthPx)
        && DepthMode == other.DepthMode
        && LineStyle == other.LineStyle
        && Join == other.Join
        && Cap == other.Cap
        && DashPeriodPx.Equals(other.DashPeriodPx)
        && DurationSeconds.Equals(other.DurationSeconds)
        && Group == other.Group
        && LayerMask == other.LayerMask;

    public override int GetHashCode()
    {
        HashCode hash = default;
        hash.Add(Color);
        hash.Add(LineWidthPx);
        hash.Add(DepthMode);
        hash.Add(LineStyle);
        hash.Add(Join);
        hash.Add(Cap);
        hash.Add(DashPeriodPx);
        hash.Add(DurationSeconds);
        hash.Add(Group);
        hash.Add(LayerMask);
        return hash.ToHashCode();
    }

    public GizmoStyle WithColor(Color color) => this with { Color = color };

    public GizmoStyle WithLineWidth(float lineWidthPx)
    {
        RuntimeReferenceGuards.RequirePositive(lineWidthPx, nameof(lineWidthPx));
        return this with { LineWidthPx = MathF.Max(lineWidthPx, 0.25f) };
    }

    public GizmoStyle WithDepthMode(GizmoDepthMode depthMode) => this with { DepthMode = depthMode };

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

    public GizmoStyle WithGroup(GizmoGroup group) => this with { Group = group };

    public GizmoStyle WithLayerMask(RenderLayerMask layerMask) => this with { LayerMask = layerMask };
}
