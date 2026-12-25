using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Tilemap3D;

/// <summary>The first occupied cell a <see cref="Tilemap3D"/> or
/// <see cref="TileData3D"/> raycast meets.</summary>
/// <param name="Cell">The cell hit.</param>
/// <param name="Normal">The step in cell coordinates from the hit cell to the
/// cell the ray came from, across the face it entered through: on square
/// cells that face's outward normal, one axis at -1 or 1. Zero when the ray
/// starts inside the cell.</param>
/// <param name="Distance">How far along the ray the cell starts, in the units
/// the ray was cast in.</param>
/// <param name="Value">The tile in the cell.</param>
public readonly record struct CellHit(Vector3Int Cell, Vector3Int Normal, float Distance, TileCell3D Value);
