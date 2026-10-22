namespace Acacia.Engine.Lighting3D;

/// <summary>How hard a lighting bake works. One seed always bakes the same lighting.</summary>
public class LightingBakeProfile : AcaciaData
{
    /// <summary>Paths traced from each probe; at least one.</summary>
    public uint samples = 256;

    /// <summary>The most diffuse reflections a path takes.</summary>
    public uint bounces = 3;

    public ulong seed = 0;
}
