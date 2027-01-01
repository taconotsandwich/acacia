namespace Acacia.Engine.Audio;

public readonly record struct AudioOnsetOptions
{
    private readonly int? _windowSize;
    private readonly int? _hopSize;
    private readonly float? _sensitivity;
    private readonly float? _historyMs;
    private readonly float? _minIntervalMs;
    private readonly float? _silenceDb;
    private readonly int? _eventCapacity;

    public int WindowSize
    {
        get => _windowSize ?? 1024;
        init => _windowSize = AudioUnset.Store(value, 1024);
    }
    public int HopSize
    {
        get => _hopSize ?? 256;
        init => _hopSize = AudioUnset.Store(value, 256);
    }

    /// <summary>Threshold is preceding flux mean plus this many standard deviations.</summary>
    public float Sensitivity
    {
        get => _sensitivity ?? 1.5f;
        init => _sensitivity = AudioUnset.Store(value, 1.5f);
    }
    public float HistoryMs
    {
        get => _historyMs ?? 200f;
        init => _historyMs = AudioUnset.Store(value, 200f);
    }
    public float MinIntervalMs
    {
        get => _minIntervalMs ?? 50f;
        init => _minIntervalMs = AudioUnset.Store(value, 50f);
    }
    public float SilenceDb
    {
        get => _silenceDb ?? -60f;
        init => _silenceDb = AudioUnset.Store(value, -60f);
    }
    public int EventCapacity
    {
        get => _eventCapacity ?? 64;
        init => _eventCapacity = AudioUnset.Store(value, 64);
    }
}
