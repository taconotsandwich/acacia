namespace Acacia.Engine.Audio;

public readonly record struct AudioConstantQOptions
{
    private readonly float? _minHz;
    private readonly int? _bands;
    private readonly int? _bandsPerOctave;
    private readonly int? _hopSize;

    public float MinHz
    {
        get => _minHz ?? 55f;
        init => _minHz = AudioUnset.Store(value, 55f);
    }
    public int Bands
    {
        get => _bands ?? 84;
        init => _bands = AudioUnset.Store(value, 84);
    }
    public int BandsPerOctave
    {
        get => _bandsPerOctave ?? 12;
        init => _bandsPerOctave = AudioUnset.Store(value, 12);
    }
    public int HopSize
    {
        get => _hopSize ?? 1024;
        init => _hopSize = AudioUnset.Store(value, 1024);
    }
    public AudioSpectrumWindow Window { get; init; }
}
