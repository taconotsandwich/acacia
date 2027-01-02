namespace Acacia.Engine.Audio;

/// <summary>Linear amplitude after sample-rate smoothing; RMS mode smooths channel-averaged power.</summary>
public readonly record struct AudioEnvelopeSnapshot(float Level, int SampleRate, ulong DspSample, ulong Sequence);
