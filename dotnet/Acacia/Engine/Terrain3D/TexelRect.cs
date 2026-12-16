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
/// A texel-space sub-rectangle of a tile heightmap, used by
/// <see cref="Terrain3D.WriteHeights"/> / <see cref="Terrain3D.ReadHeights"/>.
/// </summary>
/// <param name="X">Left edge in texels (0-based).</param>
/// <param name="Y">Top edge in texels (0-based).</param>
/// <param name="Width">Width in texels (must be positive).</param>
/// <param name="Height">Height in texels (must be positive).</param>
internal readonly record struct TexelRect(int X, int Y, int Width, int Height);
