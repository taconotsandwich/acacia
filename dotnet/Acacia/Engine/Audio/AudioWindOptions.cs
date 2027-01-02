namespace Acacia.Engine.Audio;

internal readonly record struct AudioWindOptions
{
    private readonly uint? _seed;
    private readonly float? _speed;
    private readonly float? _intensity;
    private readonly float? _lowHz;
    private readonly float? _highHz;
    private readonly float? _q;
    private readonly float? _turbulence;

    public uint Seed
    {
        get => _seed ?? 0x9E37_79B9;
        init => _seed = Unset.Store<uint>(value, 0x9E37_79B9);
    }
    public float Speed
    {
        get => _speed ?? 0.5f;
        init => _speed = Unset.Store(value, 0.5f);
    }
    public float Intensity
    {
        get => _intensity ?? 1f;
        init => _intensity = Unset.Store(value, 1f);
    }
    public float LowHz
    {
        get => _lowHz ?? 200f;
        init => _lowHz = Unset.Store(value, 200f);
    }
    public float HighHz
    {
        get => _highHz ?? 4000f;
        init => _highHz = Unset.Store(value, 4000f);
    }
    public float Q
    {
        get => _q ?? 1f;
        init => _q = Unset.Store(value, 1f);
    }
    public float Turbulence
    {
        get => _turbulence ?? 0.3f;
        init => _turbulence = Unset.Store(value, 0.3f);
    }
}
