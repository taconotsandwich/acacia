using Acacia.Engine.Serialization;

namespace Acacia.Engine.Lighting3D;

/// <summary>How hard a lighting bake works. One seed always bakes the same lighting.</summary>
[IgnoreUnknownKeys]
public class LightingBakeProfileAsset : AcaciaDataAsset
{
    /// <summary>Paths traced from each probe; at least one.</summary>
    public uint samples = 256;

    /// <summary>The most diffuse reflections a path takes.</summary>
    public uint bounces = 3;

    public ulong seed = 0;
    public uint lightmap_texels_per_unit = 16;
    public uint lightmap_max_size = 1024;
    public bool denoise_lightmaps = true;
}
