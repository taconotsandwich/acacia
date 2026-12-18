namespace Acacia.Engine.Audio;

/// <summary>Spatial falloff settings for a sound.</summary>
public readonly record struct AudioAttenuationPoint(float Distance, float Gain);
