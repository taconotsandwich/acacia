using System.Text.Json.Nodes;
using Acacia.Editor.Inspection;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Terrain2D;
using Xunit;

namespace Acacia.Editor.Tests;

public enum AuthoredValuesMode
{
    Always,
    OnDemand = 2,
}
