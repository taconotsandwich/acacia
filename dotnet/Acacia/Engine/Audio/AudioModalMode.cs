namespace Acacia.Engine.Audio;

/// <summary>
/// One decaying sine: frequency in Hz, seconds to fall 60 dB, and the amplitude a full strike gives it.
/// </summary>
internal readonly record struct AudioModalMode(float Frequency, float Decay, float Gain);
