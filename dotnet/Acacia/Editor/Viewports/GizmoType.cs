using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Viewports;

/// <summary>The selection states a gizmo drawer runs in, and the one it is called for.</summary>
[Flags]
public enum GizmoType
{
    /// <summary>The node is selected.</summary>
    Selected = 1,

    /// <summary>The node is not selected.</summary>
    NotSelected = 2,
}
