using Acacia.Engine.Serialization;

namespace Acacia.Engine.Lighting3D;

/// <summary>How hard a lighting bake works. One seed always bakes the same lighting.</summary>
[IgnoreUnknownKeys]
public class LightingBakeProfileAsset : AcaciaDataAsset
{
    /// <summary>Paths traced from each probe; at least one.</summary>
    public uint Samples = 256;

    /// <summary>The most diffuse reflections a path takes.</summary>
    public uint Bounces = 3;

    public ulong Seed = 0;
    public uint LightmapTexelsPerUnit = 16;
    public uint LightmapMaxSize = 1024;
    public bool DenoiseLightmaps = true;
}
