using System.Text.Json.Nodes;
using Acacia.Editor.Inspection;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Terrain2D;
using Xunit;

namespace Acacia.Editor.Tests;

[Flags]
public enum AuthoredValuesLayers
{
    None = 0,
    Ground = 1,
    Water = 2,
}
