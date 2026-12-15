using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Viewports;

/// <summary>
/// Draws gizmos in the Viewport for every node that carries the script type
/// of the method's <see cref="GizmoTarget{T}"/> parameter, in the selection
/// states <see cref="Type"/> names. The method is static and takes
/// <c>(GizmoTarget&lt;T&gt; target, GizmoType type)</c>; several drawers may
/// draw for one script type. Drawers run in edit mode, once per rendered
/// frame.
/// </summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class DrawGizmoAttribute : Attribute
{
    public DrawGizmoAttribute(GizmoType type) => Type = type;

    /// <summary>The selection states the drawer runs in.</summary>
    public GizmoType Type { get; }
}
