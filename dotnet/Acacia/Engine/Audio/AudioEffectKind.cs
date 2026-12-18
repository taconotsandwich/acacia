namespace Acacia.Engine.Audio;

public enum AudioEffectKind : byte
{
    LowPass = 0,
    HighPass = 1,
    BandPass = 2,
    Notch = 3,
    LowShelf = 4,
    HighShelf = 5,
    Peaking = 6,
    Gain = 7,
    Pan = 8,
    Delay = 9,
    Compressor = 10,
    Limiter = 11,
    Gate = 12,
    Reverb = 13,
    ConvolutionReverb = 14,
    Eq = 15,
    Chorus = 16,
    Flanger = 17,
    Phaser = 18,
    Tremolo = 19,
    Distortion = 20,
    Bitcrusher = 21,
    PitchShift = 22,
    Normalize = 23,

    /// <summary>An effect a Rust script inserted. Managed scripts read, tune, bypass and remove it,
    /// but cannot add one: an effect implementation cannot cross the C ABI.</summary>
    Custom = 24,
    MultibandDynamics = 25,
    Harmonizer = 26,
}
