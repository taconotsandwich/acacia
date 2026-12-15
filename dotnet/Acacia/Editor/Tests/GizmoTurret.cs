using System.Text.Json;
using Acacia.Editor.Authoring;
using Acacia.Editor.Viewports;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

/// <summary>The script the gizmo fixture draws for; abstract, so nothing registers it.</summary>
public abstract class GizmoTurret : AcaciaScript
{
}
