namespace Acacia.Engine.Audio;

/// <summary>Distance attenuation model for spatial audio.</summary>
public enum AudioAttenuationMode : byte
{
    Linear = 0,
    Inverse = 1,
    InverseSquared = 2,
    Logarithmic = 3,
    Custom = 4,
}
