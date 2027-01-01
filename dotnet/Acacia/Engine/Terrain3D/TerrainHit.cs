#nullable enable
using System.Numerics;

namespace Acacia.Engine.Terrain3D;

/// <summary>Where a <see cref="Terrain3D.Raycast"/> met the terrain.</summary>
/// <param name="Point">The point of the surface the ray met, in world space.</param>
/// <param name="Normal">The surface normal there.</param>
/// <param name="Distance">How far along the ray the point lies, in world units.</param>
public readonly record struct TerrainHit(Vector3 Point, Vector3 Normal, float Distance);
