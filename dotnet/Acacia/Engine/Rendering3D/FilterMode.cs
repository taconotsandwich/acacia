namespace Acacia.Engine.Rendering3D;

/// <summary>How a texture is sampled between texels. The byte values match the engine's filter mode.</summary>
public enum FilterMode : byte
{
    Nearest = 0,
    Linear = 1,
}
