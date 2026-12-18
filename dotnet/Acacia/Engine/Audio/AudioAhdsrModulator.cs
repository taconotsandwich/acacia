namespace Acacia.Engine.Audio;

/// <summary>
/// Linear envelope with times in seconds and Sustain in [0,1]. KeyOff begins release from the current level; completion
/// holds zero output without stopping the voice.
/// </summary>
public sealed record AudioAhdsrModulator(float Attack, float Hold, float Decay, float Sustain, float Release)
    : AudioModulator;
