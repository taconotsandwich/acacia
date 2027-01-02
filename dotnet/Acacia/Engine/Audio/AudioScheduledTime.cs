namespace Acacia.Engine.Audio;

/// <summary>An absolute sample or a retained position on a musical clock.</summary>
public abstract record AudioScheduledTime
{
    private AudioScheduledTime() { }

    /// <summary>A sample of the mixer's clock, which no tempo change moves.</summary>
    public sealed record DspSample(ulong Sample) : AudioScheduledTime;

    /// <summary>A position that follows tempo changes until it is rendered.</summary>
    public sealed record Musical(MusicalTime Time) : AudioScheduledTime;

    /// <summary>
    /// Last deadline the renderer accepted. A queued tempo change shows once the
    /// renderer takes it, before its next block.
    /// </summary>
    public unsafe ulong DeadlineSample
    {
        get
        {
            if (this is DspSample at)
                return at.Sample;
            MusicalTime time = ((Musical)this).Time;
            ulong sample;
            StatusCode status = NativeMethods.acacia_audio_schedule_read(time.Handle, (IntPtr)(&sample));
            GC.KeepAlive(time);
            AudioInterop.Check(status, "Audio schedule read failed");
            return sample;
        }
    }

    internal (byte Kind, ulong Value) Native =>
        this switch
        {
            DspSample at => (0, at.Sample),
            Musical musical => (1, musical.Time.Handle),
            _ => throw new InvalidOperationException("The scheduled time has no native form."),
        };
}
