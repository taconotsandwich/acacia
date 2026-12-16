using Acacia.Engine.Serialization;

namespace Acacia.Engine.Terrain3D;

/// <summary>
/// Project-wide terrain configuration including grid dimensions, resolution, and streaming distances.
/// </summary>
[IgnoreUnknownKeys]
[ProjectSettings("terrain")]
public class TerrainSettingsAsset : AcaciaDataAsset
{
    /// <summary>Number of terrain tiles along the X axis.</summary>
    public int grid_size_x = 4;

    /// <summary>Number of terrain tiles along the Y axis.</summary>
    public int grid_size_y = 4;

    /// <summary>World-space size of each terrain tile in meters.</summary>
    public float tile_world_size = 256.0f;

    /// <summary>Minimum height value in the terrain height range.</summary>
    public float height_range_min = 0.0f;

    /// <summary>Maximum height value in the terrain height range.</summary>
    public float height_range_max = 600.0f;

    /// <summary>Resolution of each tile's heightmap in texels per side.</summary>
    public int heightmap_resolution = 513;

    /// <summary>Resolution of each tile's splatmap (material weight texture) in texels per side.</summary>
    public int splatmap_resolution = 512;

    /// <summary>Texture format for heightmap storage (e.g. "R16Unorm").</summary>
    public string heightmap_format = "R16Unorm";

    /// <summary>Base resolution of the geometry clipmap used for terrain LOD.</summary>
    public int clipmap_base_resolution = 64;

    /// <summary>Resolution of the collision heightfield per tile.</summary>
    public int collision_resolution = 129;

    /// <summary>Maximum number of material layers that can be painted on a single tile.</summary>
    public int max_material_layers = 16;

    /// <summary>Tile distance at which terrain tiles are streamed in.</summary>
    public int streaming_load_distance = 2;

    /// <summary>Tile distance at which terrain tiles are unloaded.</summary>
    public int streaming_unload_distance = 3;
}
