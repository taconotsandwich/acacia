// Tests for `Acacia.Engine.Terrain3D.TerrainEditor`. Spec
// the design notes §12 "TerrainEditor (Editor-Only)".
//
// Invalid argument and detached-terrain checks are handled entirely
// in managed code before the edit-mode probe or authoring FFI calls.
// Live authoring calls are covered by the cross-crate integration
// suite in a process that hosts the native FFI.
using System.Numerics;

using Acacia.Engine;
using Acacia.Engine.Terrain3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class TerrainEditorTests
{
    private static Terrain3D.Terrain3D NewBareTerrain() => new();

    // -----------------------------------------------------------------
    // Validation: argument-shape failures throw before any FFI call.
    // -----------------------------------------------------------------

    [Fact]
    public void SetHeight_ThrowsOnNullTerrain()
    {
        Assert.Throws<ArgumentNullException>(
            () => TerrainEditor.SetHeight(null!, Vector3.Zero, 1.0f));
    }

    [Fact]
    public void SetHeight_ThrowsOnNonFiniteHeight()
    {
        Assert.Throws<ArgumentException>(
            () => TerrainEditor.SetHeight(NewBareTerrain(), Vector3.Zero, float.NaN));
    }

    [Fact]
    public void AddHeight_ThrowsOnNonFiniteDelta()
    {
        Assert.Throws<ArgumentException>(
            () => TerrainEditor.AddHeight(NewBareTerrain(), Vector3.Zero, float.NaN, 1.0f, 0.5f));
    }

    [Fact]
    public void Smooth_ThrowsOnZeroRadius()
    {
        Assert.Throws<ArgumentException>(
            () => TerrainEditor.Smooth(NewBareTerrain(), Vector3.Zero, 0.0f, 0.5f));
    }

    [Fact]
    public void Smooth_ThrowsOnOutOfRangeStrength()
    {
        Assert.Throws<ArgumentException>(
            () => TerrainEditor.Smooth(NewBareTerrain(), Vector3.Zero, 1.0f, 1.5f));
    }

    [Fact]
    public void Flatten_ThrowsOnNonFiniteTarget()
    {
        Assert.Throws<ArgumentException>(
            () => TerrainEditor.Flatten(
                NewBareTerrain(), Vector3.Zero, float.PositiveInfinity, 1.0f, 0.5f));
    }

    [Fact]
    public void Paint_ThrowsOnNegativeLayerIndex()
    {
        Assert.Throws<ArgumentOutOfRangeException>(
            () => TerrainEditor.Paint(
                NewBareTerrain(), Vector3.Zero, -1, 1.0f, 0.5f, 0.5f));
    }

    /// <summary>
    /// Indices at or above <see cref="Terrain3D.Terrain3D.MaxLayers"/>
    /// can never resolve to a real splat channel. The C# guard throws
    /// before the FFI call so a multi-layer paint loop fails loudly
    /// instead of silently no-op'ing.
    /// </summary>
    [Fact]
    public void Paint_ThrowsForLayerIndexPastMax()
    {
        // Hard-fail on the boundary (== MaxLayers) and a clearly
        // out-of-range value (MaxLayers + 1) — neither index has a
        // backing splat channel.
        Assert.Throws<ArgumentOutOfRangeException>(
            () => TerrainEditor.Paint(
                NewBareTerrain(), Vector3.Zero,
                Terrain3D.Terrain3D.MaxLayers, 1.0f, 0.5f, 0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => TerrainEditor.Paint(
                NewBareTerrain(), Vector3.Zero,
                Terrain3D.Terrain3D.MaxLayers + 1, 1.0f, 0.5f, 0.5f));
    }

    /// <summary>
    /// The largest valid index (<c>MaxLayers - 1</c>) must pass the
    /// C# bounds check. The downstream FFI call still surfaces as
    /// <see cref="InvalidOperationException"/> here because the bare
    /// terrain has a dangling entity — the point of this test is to
    /// prove the bounds guard does not reject a legal index.
    /// </summary>
    [Fact]
    public void Paint_AcceptsMaxLayerIndex()
    {
        // ArgumentOutOfRangeException would mean the bounds check
        // wrongly rejected a legal index. InvalidEntityException
        // is the expected outcome here because the bare terrain has
        // the dangling default entity and validation stops before FFI.
        Assert.Throws<InvalidEntityException>(
            () => TerrainEditor.Paint(
                NewBareTerrain(), Vector3.Zero,
                Terrain3D.Terrain3D.MaxLayers - 1, 1.0f, 0.5f, 0.5f));
    }

    [Fact]
    public void Paint_ThrowsOnNonFiniteFalloff()
    {
        Assert.Throws<ArgumentException>(
            () => TerrainEditor.Paint(
                NewBareTerrain(), Vector3.Zero, 0, 1.0f, 0.5f, float.NaN));
    }

    [Fact]
    public void SetHole_ThrowsOnNegativeRadius()
    {
        Assert.Throws<ArgumentException>(
            () => TerrainEditor.SetHole(NewBareTerrain(), Vector3.Zero, -1.0f, true));
    }

    // -----------------------------------------------------------------
    // Detached terrain: valid-looking calls fail before the edit-mode
    // probe or authoring FFI.
    // -----------------------------------------------------------------

    [Fact]
    public void SetHeight_BareTerrain_ThrowsForDeadEntity()
    {
        var terrain = NewBareTerrain();
        Assert.Throws<InvalidEntityException>(
            () => TerrainEditor.SetHeight(terrain, Vector3.Zero, 50.0f, 4.0f));
    }

    [Fact]
    public void AddHeight_BareTerrain_ThrowsForDeadEntity()
    {
        var terrain = NewBareTerrain();
        Assert.Throws<InvalidEntityException>(
            () => TerrainEditor.AddHeight(terrain, Vector3.Zero, 5.0f, 4.0f, 0.5f));
    }

    [Fact]
    public void SetHole_BareTerrain_ThrowsForDeadEntity()
    {
        var terrain = NewBareTerrain();
        Assert.Throws<InvalidEntityException>(
            () => TerrainEditor.SetHole(terrain, Vector3.Zero, 2.0f, true));
    }
}
