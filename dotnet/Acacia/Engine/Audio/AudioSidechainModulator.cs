namespace Acacia.Engine.Audio;

/// <summary>
/// Post-fader bus level with attack/release in seconds and decibel mapping to Min/Max. Inversion maps louder keys
/// toward Min. Key delay is Audio.ModulationLatencyFrames; missing keys behave as silence.
/// </summary>
public sealed record AudioSidechainModulator(
    AudioBusId KeyBus,
    float FloorDb = -60,
    float CeilingDb = 0,
    float Attack = 0.01f,
    float Release = 0.1f,
    float Min = 0,
    float Max = 1,
    bool Inverted = false
) : AudioModulator;
