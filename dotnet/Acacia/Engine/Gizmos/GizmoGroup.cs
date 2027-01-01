#nullable enable

namespace Acacia.Engine.Gizmos;

/// <summary>Logical visibility and styling group identifier for gizmos.</summary>
public readonly record struct GizmoGroup(ushort Value)
{
    public static readonly GizmoGroup General = new(0);
    public static readonly GizmoGroup Physics = new(1);
    public static readonly GizmoGroup Navigation = new(2);
    public static readonly GizmoGroup Lighting = new(3);
    public static readonly GizmoGroup Audio = new(4);
    public static readonly GizmoGroup Terrain = new(5);
    public static readonly GizmoGroup Animation = new(6);
    public static readonly GizmoGroup Cameras = new(7);
    public static readonly GizmoGroup Particles = new(8);
    public static readonly GizmoGroup UI = new(9);
    public static readonly GizmoGroup Gameplay = new(10);
    public static readonly GizmoGroup EditorHandles = new(11);

    /// <summary>The first group a game defines; the ones below it are the engine's.</summary>
    public static readonly GizmoGroup UserStart = new(100);

    /// <summary>Create a user-defined gizmo group starting at <see cref="UserStart"/>.</summary>
    public static GizmoGroup User(ushort offset) => checked(new GizmoGroup((ushort)(UserStart.Value + offset)));
}
