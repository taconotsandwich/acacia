namespace Acacia.Engine;

/// <summary>Detected window center on the DSP clock and its positive spectral flux.</summary>
public readonly record struct AudioOnsetEvent(ulong DspSample, float Strength, uint SampleRate);
