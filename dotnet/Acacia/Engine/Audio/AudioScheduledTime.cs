namespace Acacia.Engine.Audio;

/// <summary>An absolute DSP sample or a retained musical boundary.</summary>
public readonly record struct AudioScheduledTime
{
    private readonly ulong _sample;
    private readonly AudioSchedule? _schedule;

    private AudioScheduledTime(ulong sample, AudioSchedule? schedule)
    {
        _sample = sample;
        _schedule = schedule;
    }

    public static AudioScheduledTime AtSample(ulong sample) => new(sample, null);

    public static AudioScheduledTime AtBeat(AudioSchedule schedule)
    {
        ArgumentNullException.ThrowIfNull(schedule);
        return new(0, schedule);
    }

    public bool IsMusical => _schedule is not null;
    public ulong DspSample => _schedule?.DspSample ?? _sample;

    internal (byte Kind, ulong Value) Native => _schedule is null ? ((byte)0, _sample) : ((byte)1, _schedule.Handle);
}
