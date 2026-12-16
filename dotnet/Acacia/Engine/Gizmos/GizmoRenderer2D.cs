#nullable enable

using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Gizmos;

/// <summary>
/// Managed renderer helper submitting a retained <see cref="GizmoAsset2D"/> with tint and group filtering.
/// </summary>
public sealed class GizmoRenderer2D
{
    public GizmoAsset2D Asset { get; set; } = new();
    public Color Tint { get; set; } = Color.White;
    public bool Enabled { get; set; } = true;
    public GizmoGroup Group { get; set; } = GizmoGroup.General;
    public uint LayerMask { get; set; } = uint.MaxValue;

    public void Draw(NodePose2D pose)
    {
        if (!Enabled || Asset.IsEmpty)
            return;
        using GizmoScope2D styleScope = Gizmos2D.WithStyle(
            GizmoStyle.Default.WithColor(Tint).WithGroup(Group).WithLayerMask(LayerMask)
        );
        Gizmos2D.Asset(pose, Asset);
    }
}
