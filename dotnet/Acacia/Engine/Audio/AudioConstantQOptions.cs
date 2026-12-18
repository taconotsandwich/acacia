using Acacia.Engine.Window;

namespace Acacia.Engine.Audio;

public readonly record struct AudioConstantQOptions
{
    public AudioConstantQOptions() { }

    public float MinHz { get; init; } = 55f;
    public int Bands { get; init; } = 84;
    public int BandsPerOctave { get; init; } = 12;
    public int HopSize { get; init; } = 1024;
    public AudioSpectrumWindow Window { get; init; } = AudioSpectrumWindow.Hann;
}
