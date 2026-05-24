// Tests for `Acacia.Engine.Terrain.TerrainEditor`. Spec
// the design notes §12 "TerrainEditor (Editor-Only)".
//
// Every test depends on the `acacia_ffi` dylib being loadable by
// the host:
//
// 1. `EnsureEditMode` in the SUT calls `Application.IsPlaying` ->
//    `Time.TimeScale`, which is itself an FFI call.
// 2. The wired methods dispatch their work into the
//    `acacia_terrain_editor_*` exports.
//
// In a standalone `dotnet test` host (no acacia main binary linked
// in) the dylib is absent; the tests skip rather than fail. The
// cross-crate integration suite (`tests/acacia-scripting-ffi` —
// see the `csharp_terrain_editor_wires_into_authoring_tools` test
// added in the same commit) exercises the same paths in a process
// that does host the FFI.
using System;
using System.Numerics;
using System.Runtime.InteropServices;

using Acacia.Engine;
using Acacia.Engine.Terrain;
using Xunit;

namespace Acacia.Engine.Tests;

public class TerrainEditorTests
{
    /// <summary>
    /// Probes for the dylib by trying to resolve one of the
    /// authoring FFI exports. Mirrors
    /// <see cref="CollectionsFfiAvailability.IsAvailable"/>.
    /// </summary>
    private static bool TerrainFfiAvailable
    {
        get
        {
            try
            {
                IntPtr handle = NativeLibrary.GetMainProgramHandle();
                return NativeLibrary.TryGetExport(
                    handle, "acacia_terrain_editor_set_height", out _);
            }
            catch
            {
                return false;
            }
        }
    }

    private static Terrain.Terrain NewBareTerrain() => new();

    // -----------------------------------------------------------------
    // Validation: argument-shape failures throw before any FFI call
    // (other than the edit-mode probe). The early-out paths exercise
    // the C# parameter checks added alongside the FFI wiring.
    // -----------------------------------------------------------------

    [Fact]
    public void SetHeight_ThrowsOnNullTerrain()
    {
        if (!TerrainFfiAvailable) return;
        Assert.Throws<ArgumentNullException>(
            () => TerrainEditor.SetHeight(null!, Vector3.Zero, 1.0f));
    }

    [Fact]
    public void SetHeight_ThrowsOnNonFiniteHeight()
    {
        if (!TerrainFfiAvailable) return;
        Assert.Throws<ArgumentException>(
            () => TerrainEditor.SetHeight(NewBareTerrain(), Vector3.Zero, float.NaN));
    }

    [Fact]
    public void AddHeight_ThrowsOnNonFiniteDelta()
    {
        if (!TerrainFfiAvailable) return;
        Assert.Throws<ArgumentException>(
            () => TerrainEditor.AddHeight(NewBareTerrain(), Vector3.Zero, float.NaN, 1.0f, 0.5f));
    }

    [Fact]
    public void Smooth_ThrowsOnZeroRadius()
    {
        if (!TerrainFfiAvailable) return;
        Assert.Throws<ArgumentException>(
            () => TerrainEditor.Smooth(NewBareTerrain(), Vector3.Zero, 0.0f, 0.5f));
    }

    [Fact]
    public void Smooth_ThrowsOnOutOfRangeStrength()
    {
        if (!TerrainFfiAvailable) return;
        Assert.Throws<ArgumentException>(
            () => TerrainEditor.Smooth(NewBareTerrain(), Vector3.Zero, 1.0f, 1.5f));
    }

    [Fact]
    public void Flatten_ThrowsOnNonFiniteTarget()
    {
        if (!TerrainFfiAvailable) return;
        Assert.Throws<ArgumentException>(
            () => TerrainEditor.Flatten(
                NewBareTerrain(), Vector3.Zero, float.PositiveInfinity, 1.0f, 0.5f));
    }

    [Fact]
    public void Paint_ThrowsOnNegativeLayerIndex()
    {
        if (!TerrainFfiAvailable) return;
        Assert.Throws<ArgumentOutOfRangeException>(
            () => TerrainEditor.Paint(
                NewBareTerrain(), Vector3.Zero, -1, 1.0f, 0.5f, 0.5f));
    }

    /// <summary>
    /// Indices at or above <see cref="Terrain.Terrain.MaxLayers"/>
    /// can never resolve to a real splat channel. The C# guard throws
    /// before the FFI call so a multi-layer paint loop fails loudly
    /// instead of silently no-op'ing.
    /// </summary>
    [Fact]
    public void Paint_ThrowsForLayerIndexPastMax()
    {
        if (!TerrainFfiAvailable) return;
        // Hard-fail on the boundary (== MaxLayers) and a clearly
        // out-of-range value (MaxLayers + 1) — neither index has a
        // backing splat channel.
        Assert.Throws<ArgumentOutOfRangeException>(
            () => TerrainEditor.Paint(
                NewBareTerrain(), Vector3.Zero,
                Terrain.Terrain.MaxLayers, 1.0f, 0.5f, 0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => TerrainEditor.Paint(
                NewBareTerrain(), Vector3.Zero,
                Terrain.Terrain.MaxLayers + 1, 1.0f, 0.5f, 0.5f));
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
        if (!TerrainFfiAvailable) return;
        // ArgumentOutOfRangeException would mean the bounds check
        // wrongly rejected a legal index. InvalidOperationException
        // is the expected outcome here (entity is dead -> FFI returns
        // EntityDead -> ThrowIfFfiFailed converts to IOE).
        Assert.Throws<InvalidOperationException>(
            () => TerrainEditor.Paint(
                NewBareTerrain(), Vector3.Zero,
                Terrain.Terrain.MaxLayers - 1, 1.0f, 0.5f, 0.5f));
    }

    [Fact]
    public void Paint_ThrowsOnNonFiniteFalloff()
    {
        if (!TerrainFfiAvailable) return;
        Assert.Throws<ArgumentException>(
            () => TerrainEditor.Paint(
                NewBareTerrain(), Vector3.Zero, 0, 1.0f, 0.5f, float.NaN));
    }

    [Fact]
    public void SetHole_ThrowsOnNegativeRadius()
    {
        if (!TerrainFfiAvailable) return;
        Assert.Throws<ArgumentException>(
            () => TerrainEditor.SetHole(NewBareTerrain(), Vector3.Zero, -1.0f, true));
    }

    // -----------------------------------------------------------------
    // FFI smoke: when the dylib is available, calling against a bare
    // terrain (Entity is the dangling default) should return an
    // EntityDead StatusCode from the Rust side and surface as an
    // InvalidOperationException. Proves the DllImport is wired to a
    // live symbol that runs through to the early-out path.
    // -----------------------------------------------------------------

    [Fact]
    public void SetHeight_BareTerrain_ThrowsForDeadEntity()
    {
        if (!TerrainFfiAvailable) return;
        var terrain = NewBareTerrain();
        // Dangling Entity (bits = 0) is not alive; the FFI's
        // `is_alive` check fires first and returns EntityDead.
        Assert.Throws<InvalidOperationException>(
            () => TerrainEditor.SetHeight(terrain, Vector3.Zero, 50.0f, 4.0f));
    }

    [Fact]
    public void AddHeight_BareTerrain_ThrowsForDeadEntity()
    {
        if (!TerrainFfiAvailable) return;
        var terrain = NewBareTerrain();
        Assert.Throws<InvalidOperationException>(
            () => TerrainEditor.AddHeight(terrain, Vector3.Zero, 5.0f, 4.0f, 0.5f));
    }

    [Fact]
    public void SetHole_BareTerrain_ThrowsForDeadEntity()
    {
        if (!TerrainFfiAvailable) return;
        var terrain = NewBareTerrain();
        Assert.Throws<InvalidOperationException>(
            () => TerrainEditor.SetHole(terrain, Vector3.Zero, 2.0f, true));
    }
}
