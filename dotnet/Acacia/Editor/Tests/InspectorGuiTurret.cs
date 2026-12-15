using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;

namespace Acacia.Editor.Tests;

/// <summary>The script the inspector GUI fixtures edit; abstract, so nothing registers it.</summary>
public abstract class InspectorGuiTurret : AcaciaScript
{
    public float Range;
}
