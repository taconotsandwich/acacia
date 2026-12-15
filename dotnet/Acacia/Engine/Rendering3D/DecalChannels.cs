namespace Acacia.Engine.Rendering3D;

/// <summary>GBuffer decal projection channels.</summary>
[Flags]
public enum DecalChannels : byte
{
    None = 0,
    Albedo = 1,
    Normal = 2,
    Roughness = 4,
    All = Albedo | Normal | Roughness,
}
