namespace Acacia.Engine.Audio;

/// <summary>
/// A periodic signal between Min and Max (0..16, or -16..16 for addition, pan, transposition or effect parameters).
/// Phase is in cycles [0,1); frequency is (0,1000] Hz.
/// </summary>
public sealed record AudioLfoModulator(
    AudioLfoWaveform Waveform,
    float FrequencyHz,
    float Min = 0,
    float Max = 1,
    float Phase = 0
) : AudioModulator;
