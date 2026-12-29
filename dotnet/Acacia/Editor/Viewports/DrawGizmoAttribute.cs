namespace Acacia.Editor.Viewports;

/// <summary>
/// Marks a static gizmo drawer method for a C# script (<see cref="GizmoTarget{T}"/>)
/// or descriptor key (<see cref="GizmoTarget"/>), in the selection states
/// <see cref="Type"/> names. Drawers run in edit mode, once per rendered frame.
/// Shapes are depth-tested (hidden behind 3D geometry) in the 3D view and drawn
/// on top in the 2D view.
/// </summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class DrawGizmoAttribute : Attribute
{
    /// <summary>
    /// Draws gizmos for the C# script named by the method's <see cref="GizmoTarget{T}"/> parameter.
    /// </summary>
    public DrawGizmoAttribute(GizmoType type) => Type = type;

    /// <summary>Draws gizmos for every node carrying <paramref name="componentKey"/>.</summary>
    public DrawGizmoAttribute(string componentKey, GizmoType type)
    {
        ComponentKey = componentKey;
        Type = type;
    }

    /// <summary>
    /// Target descriptor key, or <see langword="null"/> when inferred from <see cref="GizmoTarget{T}"/>.
    /// </summary>
    public string? ComponentKey { get; }

    /// <summary>The selection states the drawer runs in.</summary>
    public GizmoType Type { get; }
}
