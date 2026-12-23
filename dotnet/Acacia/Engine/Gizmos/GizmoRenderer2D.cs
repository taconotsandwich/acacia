#nullable enable

using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Gizmos;

/// <summary>
/// Managed renderer helper submitting a <see cref="RetainedGizmo2D"/> with tint and group filtering.
/// </summary>
public sealed class GizmoRenderer2D
{
    public RetainedGizmo2D Gizmo { get; set; } = new();
    public Color Tint { get; set; } = Color.White;
    public bool Enabled { get; set; } = true;
    public GizmoGroup Group { get; set; } = GizmoGroup.General;
    public RenderLayerMask LayerMask { get; set; } = RenderLayerMask.All;

    public void Draw(NodePose2D pose)
    {
        if (!Enabled || Gizmo.IsEmpty)
            return;
        using GizmoScope2D styleScope = Gizmos2D.WithStyle(
            GizmoStyle.Default.WithColor(Tint).WithGroup(Group).WithLayerMask(LayerMask)
        );
        Gizmos2D.Stamp(pose, Gizmo);
    }
}
