using System.Numerics;
using Acacia.Engine;

namespace Acacia.Editor.Tests;

/// <summary>The script the frame bounds fixture edits; abstract, so nothing registers it.</summary>
public abstract class FramedTestScript : AcaciaScript
{
    public Vector3 Size;
}
