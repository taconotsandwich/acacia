// C# wrapper for the Rust `acacia_terrain::Terrain3D` ECS component.
//
// Exposes the terrain root
// component to scripts: read-only configuration (read through the FFI
// from the component and its loaded `TerrainData` asset), the
// clipmap, collision and streaming settings (read and written through
// the FFI on the component), plus the CPU-side sampling queries
// (`SampleHeight`, `SampleNormal`, `SampleSplat`, `IsHole`, `Raycast`)
// wired to the generated Rust FFI exports.
//
// ## Entity attachment
//
// The wrapper is created by the native component registry for an
// entity that carries the Rust component; scripts reach it through
// `Node.TryGet<Terrain3D>()` or `Terrain3D.Of(entity)`. A wrapper whose
// entity has died gets an InvalidEntityException from sampling and
// editor APIs instead of silently querying a dangling entity.
#nullable enable

namespace Acacia.Engine.Terrain3D;

/// <summary>
/// Streaming/residency state of a terrain tile. Mirrors the Rust
/// <c>acacia_terrain::TileState</c>; the integer values match the wire
/// encoding of <c>acacia_terrain3d_get_tile_state</c>.
/// </summary>
internal enum TerrainTileState
{
    /// <summary>No content resident; the cell is empty.</summary>
    Unloaded = 0,

    /// <summary>Content load in flight.</summary>
    Loading = 1,

    /// <summary>Content resident in CPU memory but not yet on the GPU.</summary>
    Loaded = 2,

    /// <summary>Content resident and rendering/physics-eligible.</summary>
    Active = 3,
}
