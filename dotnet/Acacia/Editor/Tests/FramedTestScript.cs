using System.Numerics;
using System.Text.Json.Nodes;
using Acacia.Editor.Inspection;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Editor.Tests;

/// <summary>The script the frame bounds fixture edits; abstract, so nothing registers it.</summary>
public abstract class FramedTestScript : AcaciaScript
{
    public Vector3 Size;
}
