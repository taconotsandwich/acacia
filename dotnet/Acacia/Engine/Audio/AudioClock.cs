namespace Acacia.Engine.Audio;

public static class AudioClock
{
    /// <summary>Retain the next position on a grid, inclusive of now. It follows
    /// tempo changes until first rendered use. Immediate is not a musical grid.</summary>
    public static unsafe AudioScheduledTime ScheduleQuantized(Quantization quantization)
    {
        Validate(quantization);
        AudioGuards.RequireParameter(
            quantization != Quantization.Immediate,
            "musical schedule",
            "quantized schedule requires a musical grid"
        );
        ulong handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_clock_schedule_quantized(
                quantization.WireKind,
                quantization.WireMultiple,
                (IntPtr)(&handle)
            ),
            "Quantized schedule creation failed"
        );
        return new AudioScheduledTime.Musical(new MusicalTime(handle));
    }

    /// <summary>Retain a beat position that follows tempo changes until its
    /// first rendered use. Absolute sample schedules remain fixed.</summary>
    public static unsafe AudioScheduledTime ScheduleBeat(double beat)
    {
        AudioGuards.RequireParameter(
            double.IsFinite(beat) && beat >= 0,
            "musical schedule",
            "beat must be finite and nonnegative"
        );
        ulong handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_clock_schedule_beat(beat, (IntPtr)(&handle)),
            "Musical schedule creation failed"
        );
        return new AudioScheduledTime.Musical(new MusicalTime(handle));
    }

    /// <summary>
    /// Nonzero ticks per quarter note for NextTick, default 480. Changes affect future quantization and subscriptions;
    /// resolved DSP samples remain fixed. Dense ticks can share a DSP sample.
    /// </summary>
    public static int TicksPerQuarterNote
    {
        get
        {
            ushort ticks = NativeMethods.acacia_audio_clock_get_ticks_per_quarter_note();
            if (ticks == 0)
                throw AudioException.Failure("Tick resolution read failed");
            return ticks;
        }
        set
        {
            AudioGuards.RequireParameter(
                value is >= 1 and <= ushort.MaxValue,
                "ticks_per_quarter_note",
                "must be in 1..=65535"
            );
            AudioInterop.Check(
                NativeMethods.acacia_audio_clock_set_ticks_per_quarter_note((ushort)value),
                "Tick resolution change failed"
            );
        }
    }

    public static IDisposable OnBeat(Action<AudioBeatEvent> callback) => AudioEventDispatcher.OnBeat(callback);

    public static IDisposable OnBar(Action<AudioBarEvent> callback) => AudioEventDispatcher.OnBar(callback);

    public static IDisposable OnSubdivision(Action<AudioSubdivisionEvent> callback) =>
        AudioEventDispatcher.OnSubdivision(callback);

    public static double Bpm
    {
        get => ReadFinite(NativeMethods.acacia_audio_clock_get_bpm(), "Audio tempo read failed");
        set
        {
            AudioGuards.RequireParameter(double.IsFinite(value) && value > 0, "bpm", "must be positive and finite");
            AudioInterop.Check(NativeMethods.acacia_audio_clock_set_bpm(value), "Audio tempo change failed");
        }
    }

    public static (byte BeatsPerBar, byte BeatUnit) TimeSignature
    {
        get
        {
            ushort value = NativeMethods.acacia_audio_clock_get_signature();
            if (value == 0)
                throw AudioException.Failure("Audio time signature read failed");
            return ((byte)(value & 255), (byte)(value >> 8));
        }
        set
        {
            ArgumentOutOfRangeException.ThrowIfZero(value.BeatsPerBar);
            ArgumentOutOfRangeException.ThrowIfZero(value.BeatUnit);
            AudioInterop.Check(
                NativeMethods.acacia_audio_clock_set_signature(value.BeatsPerBar, value.BeatUnit),
                "Audio time signature change failed"
            );
        }
    }

    public static double CurrentBeat =>
        ReadFinite(NativeMethods.acacia_audio_clock_get_beat(), "Audio beat read failed");

    public static uint CurrentBar
    {
        get
        {
            uint bar = NativeMethods.acacia_audio_clock_get_bar();
            if (bar == 0)
                throw AudioException.Failure("Audio bar read failed");
            return bar;
        }
    }

    /// <summary>
    /// Follow the same origin-anchored grid as QuantizeTo. Tempo, meter and tick-resolution changes affect future
    /// notices. Immediate is not a grid.
    /// </summary>
    public static void SubscribeSubdivision(Quantization quantization)
    {
        Validate(quantization);
        AudioGuards.RequireParameter(
            quantization != Quantization.Immediate,
            "subdivision",
            "requires a nonzero musical grid"
        );
        AudioInterop.Check(
            NativeMethods.acacia_audio_clock_subscribe_subdivision(quantization.WireKind, quantization.WireMultiple),
            "Audio subdivision change failed"
        );
    }

    public static void UnsubscribeSubdivision(Quantization quantization)
    {
        Validate(quantization);
        AudioInterop.Check(
            NativeMethods.acacia_audio_clock_unsubscribe_subdivision(quantization.WireKind, quantization.WireMultiple),
            "Audio subdivision change failed"
        );
    }

    /// <summary>The subscribed musical grids, ordered by kind and multiple.</summary>
    public static unsafe Quantization[] Subdivisions
    {
        get
        {
            int count = NativeMethods.acacia_audio_clock_get_subdivisions(IntPtr.Zero, 0);
            if (count < 0)
                throw AudioException.Failure("Audio subdivision read failed");
            FfiAudioQuantization[] raw = new FfiAudioQuantization[count];
            fixed (FfiAudioQuantization* buffer = raw)
            {
                if (NativeMethods.acacia_audio_clock_get_subdivisions((IntPtr)buffer, raw.Length) != raw.Length)
                    throw new InvalidOperationException("Audio subdivisions changed while being read.");
            }
            Quantization[] values = new Quantization[count];
            for (int index = 0; index < count; index++)
                values[index] = Quantization.FromWire(raw[index].Kind, raw[index].Multiple);
            return values;
        }
    }

    /// <summary>
    /// Original clock notices omitted when catch-up exceeds 4096 per update; the latest notices are retained. Excludes
    /// later Rust/managed queue overflow.
    /// </summary>
    public static unsafe long DroppedNotices
    {
        get
        {
            ulong count;
            AudioInterop.Check(
                NativeMethods.acacia_audio_clock_get_dropped_notices((IntPtr)(&count)),
                "Clock notice count read failed"
            );
            return (long)count;
        }
    }

    /// <summary>
    /// Estimated frames between a sample the mixer renders now and the device playing it; zero without an output
    /// stream.
    /// </summary>
    public static unsafe ulong OutputLatencyFrames
    {
        get
        {
            ulong frames;
            AudioInterop.Check(
                NativeMethods.acacia_audio_clock_get_output_latency_frames((IntPtr)(&frames)),
                "Audio output latency read failed"
            );
            return frames;
        }
    }

    public static double OutputLatencySeconds =>
        ReadFinite(NativeMethods.acacia_audio_clock_get_output_latency_seconds(), "Audio output latency read failed");

    public static double QuantizeTo(Quantization quantization) => Resolve(quantization).Seconds;

    internal static void Validate(Quantization quantization) => quantization.Validate(nameof(quantization));

    internal static unsafe (ulong Sample, double Seconds) Resolve(Quantization quantization)
    {
        Validate(quantization);
        ulong sample;
        double seconds;
        AudioInterop.Check(
            NativeMethods.acacia_audio_clock_quantize(
                quantization.WireKind,
                quantization.WireMultiple,
                (IntPtr)(&sample),
                (IntPtr)(&seconds)
            ),
            "Audio quantization failed"
        );
        return (sample, seconds);
    }

    private static double ReadFinite(double value, string message)
    {
        if (!double.IsFinite(value))
            throw AudioException.Failure(message);
        return value;
    }
}
