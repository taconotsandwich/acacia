using System.Numerics;
using Acacia.Editor.Authoring;
using Acacia.Editor.Viewports;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Tests;

public static class GizmoDrawerFixture
{
    // Points up for a selected node and along X otherwise.
    [DrawGizmo(GizmoType.Selected | GizmoType.NotSelected)]
    public static void DrawAim(GizmoTarget<GizmoTurret> target, GizmoType type) =>
        EditorGizmos.DrawLine(
            target.Position,
            target.Position + (type == GizmoType.Selected ? Vector3.UnitY : Vector3.UnitX),
            Color.Green
        );

    [DrawGizmo(GizmoType.Selected)]
    public static void DrawRange(GizmoTarget<GizmoTurret> target, GizmoType type) =>
        EditorGizmos.DrawWireSphere(target.Position, target.Get<float>("range"));

    [DrawGizmo(GizmoType.NotSelected)]
    private static void DrawBroken(GizmoTarget<GizmoTurret> target, GizmoType type)
    {
        EditorGizmos.DrawWireCube(target.Position, Vector3.One);
        EditorGizmos.DrawWireSphere(target.Position, target.Get<float>("missing"));
    }
}
