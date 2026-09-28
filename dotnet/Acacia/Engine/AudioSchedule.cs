namespace Acacia.Engine;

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

/// <summary>A musical position that follows tempo until first rendered use.
/// Disposing releases this handle; accepted starts and stops retain their own
/// reference. Meter and tick changes do not move an already selected beat.</summary>
public sealed class AudioSchedule : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;
    internal AudioSchedule(ulong handle) => _handle = handle;
    internal ulong Handle
    {
        get
        {
            ObjectDisposedException.ThrowIf(Volatile.Read(ref _disposed) != 0, this);
            return _handle;
        }
    }

    public AudioScheduledTime Time => AudioScheduledTime.AtBeat(this);

    /// <summary>Last sample deadline accepted by the renderer. A queued tempo
    /// edit is reflected when the renderer consumes it before its next block.</summary>
    public unsafe ulong DspSample
    {
        get
        {
            ulong sample;
            AudioInterop.Check(NativeMethods.acacia_audio_schedule_read(Handle, (IntPtr)(&sample)), "Audio schedule read failed");
            return sample;
        }
    }

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
            AudioInterop.Check(NativeMethods.acacia_audio_schedule_release(_handle), "Audio schedule release failed");
    }
}
