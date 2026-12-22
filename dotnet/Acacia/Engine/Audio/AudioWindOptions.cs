namespace Acacia.Engine.Audio;

internal readonly record struct AudioWindOptions
{
    public AudioWindOptions() { }

    public uint Seed { get; init; } = 0x9E37_79B9;
    public float Speed { get; init; } = 0.5f;
    public float Intensity { get; init; } = 1f;
    public float LowHz { get; init; } = 200f;
    public float HighHz { get; init; } = 4000f;
    public float Q { get; init; } = 1f;
    public float Turbulence { get; init; } = 0.3f;
}
