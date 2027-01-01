using Acacia.Engine;

namespace Acacia.Editor;

/// <summary>How hard a lighting bake works. One seed always bakes the same lighting.</summary>
[AssetCatalogType("acacia.light3d.lightingbakeprofile")]
public class LightingBakeProfileAsset : AcaciaDataAsset
{
    /// <summary>Paths traced from each probe; at least one.</summary>
    public int Samples = 256;

    /// <summary>The most diffuse reflections a path takes.</summary>
    public int Bounces = 3;

    public ulong Seed = 0;
    public int LightmapTexelsPerUnit = 16;
    public int LightmapMaxSize = 1024;
    public bool DenoiseLightmaps = true;
}
