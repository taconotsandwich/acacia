#nullable enable

using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Gizmos;

/// <summary>
/// Managed renderer helper submitting a <see cref="RetainedGizmo3D"/> with tint and group filtering.
/// </summary>
public sealed class GizmoRenderer3D
{
    public RetainedGizmo3D Gizmo { get; set; } = new();
    public Color Tint { get; set; } = Color.White;
    public bool Enabled { get; set; } = true;
    public GizmoGroup Group { get; set; } = GizmoGroup.General;
    public RenderLayerMask LayerMask { get; set; } = RenderLayerMask.All;

    public void Draw(NodePose3D pose)
    {
        if (!Enabled || Gizmo.IsEmpty)
            return;
        using GizmoScope3D styleScope = Gizmos3D.WithStyle(
            GizmoStyle.Default.WithColor(Tint).WithGroup(Group).WithLayerMask(LayerMask)
        );
        Gizmos3D.Stamp(pose, Gizmo);
    }
}
