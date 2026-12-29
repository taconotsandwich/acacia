using Xunit;

namespace Acacia.Editor.Tests;

/// <summary>
/// Tests that drive the process-shared tilemap brush and active paint tool
/// run one at a time so 2D and 3D tool tests do not race on brush state.
/// </summary>
[CollectionDefinition(Name, DisableParallelization = true)]
public sealed class TilemapBrushCollection
{
    public const string Name = "Tilemap brush";
}
