#nullable enable

using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Gizmos;

/// <summary>
/// Managed renderer helper submitting a retained <see cref="GizmoAsset3D"/> with tint and group filtering.
/// </summary>
public sealed class GizmoRenderer3D
{
    public GizmoAsset3D Asset { get; set; } = new();
    public Color Tint { get; set; } = Color.White;
    public bool Enabled { get; set; } = true;
    public GizmoGroup Group { get; set; } = GizmoGroup.General;
    public uint LayerMask { get; set; } = uint.MaxValue;

    public void Draw(NodePose3D pose)
    {
        if (!Enabled || Asset.IsEmpty)
            return;
        using GizmoScope3D styleScope = Gizmos3D.WithStyle(
            GizmoStyle.Default.WithColor(Tint).WithGroup(Group).WithLayerMask(LayerMask)
        );
        Gizmos3D.Asset(pose, Asset);
    }
}
