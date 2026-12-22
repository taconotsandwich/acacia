namespace Acacia.Engine.Navigation;

/// <summary>
/// Names a navmesh area, 0 to 63: the tag a polygon carries and an area cost
/// table is indexed by. The default, 0, is the built-in walkable area.
/// </summary>
public readonly record struct NavAreaId(byte Value);
