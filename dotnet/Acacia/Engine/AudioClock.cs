namespace Acacia.Engine;

public enum Quantization : byte
{
    None = 0,
    NextBeat = 1,
    NextHalfBeat = 2,
    NextBar = 3,
    NextBeatMultiple = 4,
    NextWholeNote = 5,
    NextHalfNote = 6,
    NextQuarterNote = 7,
    NextEighthNote = 8,
    NextSixteenthNote = 9,
    NextThirtySecondNote = 10,
    NextDottedWholeNote = 11,
    NextDottedHalfNote = 12,
    NextDottedQuarterNote = 13,
    NextDottedEighthNote = 14,
    NextDottedSixteenthNote = 15,
    NextDottedThirtySecondNote = 16,
    NextWholeNoteTriplet = 17,
    NextHalfNoteTriplet = 18,
    NextQuarterNoteTriplet = 19,
    NextEighthNoteTriplet = 20,
    NextSixteenthNoteTriplet = 21,
    NextThirtySecondNoteTriplet = 22,
    /// <summary>The grid selected by AudioClock.TicksPerQuarterNote (default 480).</summary>
    NextTick = 23,
}

public static class AudioClock
{
    /// <summary>Nonzero ticks per quarter note for NextTick, default 480. Changes affect future quantization; resolved DSP samples remain fixed. Ticks closer than one output sample coalesce.</summary>
    public static ushort TicksPerQuarterNote
    {
        get
        {
            ushort ticks = NativeMethods.acacia_audio_clock_get_ticks_per_quarter_note();
            if (ticks == 0)
                throw new InvalidOperationException(NativeErrors.Describe("Tick resolution read failed"));
            return ticks;
        }
        set
        {
            ArgumentOutOfRangeException.ThrowIfZero(value);
            AudioInterop.Check(NativeMethods.acacia_audio_clock_set_ticks_per_quarter_note(value), "Tick resolution change failed");
        }
    }

    public static IDisposable OnBeat(Action<AudioBeatEvent> callback) => AudioEventDispatcher.OnBeat(callback);
    public static IDisposable OnBar(Action<AudioBarEvent> callback) => AudioEventDispatcher.OnBar(callback);
    public static IDisposable OnSubdivision(Action<AudioSubdivisionEvent> callback) => AudioEventDispatcher.OnSubdivision(callback);

    public static double BPM
    {
        get => ReadFinite(NativeMethods.acacia_audio_clock_get_bpm(), "Audio tempo read failed");
        set
        {
            RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            ArgumentOutOfRangeException.ThrowIfNegativeOrZero(value);
            AudioInterop.Check(NativeMethods.acacia_audio_clock_set_bpm(value), "Audio tempo change failed");
        }
    }

    public static (byte BeatsPerBar, byte BeatUnit) TimeSignature
    {
        get
        {
            ushort value = NativeMethods.acacia_audio_clock_get_signature();
            if (value == 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio time signature read failed"));
            return ((byte)(value & 255), (byte)(value >> 8));
        }
        set
        {
            ArgumentOutOfRangeException.ThrowIfZero(value.BeatsPerBar);
            ArgumentOutOfRangeException.ThrowIfZero(value.BeatUnit);
            AudioInterop.Check(NativeMethods.acacia_audio_clock_set_signature(value.BeatsPerBar, value.BeatUnit), "Audio time signature change failed");
        }
    }

    public static double CurrentBeat => ReadFinite(NativeMethods.acacia_audio_clock_get_beat(), "Audio beat read failed");

    public static uint CurrentBar
    {
        get
        {
            uint bar = NativeMethods.acacia_audio_clock_get_bar();
            if (bar == 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio bar read failed"));
            return bar;
        }
    }

    /// <summary>Report the grid of <paramref name="division"/> (8 for eighth notes, 16 for sixteenths, 12 for eighth-note triplets) through <see cref="OnSubdivision"/>.</summary>
    public static void SubscribeSubdivision(byte division)
    {
        ArgumentOutOfRangeException.ThrowIfZero(division);
        AudioInterop.Check(NativeMethods.acacia_audio_clock_subscribe_subdivision(division), "Audio subdivision change failed");
    }

    public static void UnsubscribeSubdivision(byte division) =>
        AudioInterop.Check(NativeMethods.acacia_audio_clock_unsubscribe_subdivision(division), "Audio subdivision change failed");

    /// <summary>The subscribed subdivisions, ascending.</summary>
    public static unsafe byte[] Subdivisions
    {
        get
        {
            int count = NativeMethods.acacia_audio_clock_get_subdivisions(IntPtr.Zero, 0);
            if (count < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio subdivision read failed"));
            byte[] divisions = new byte[count];
            fixed (byte* buffer = divisions)
            {
                if (NativeMethods.acacia_audio_clock_get_subdivisions((IntPtr)buffer, divisions.Length) != divisions.Length)
                    throw new InvalidOperationException("Audio subdivisions changed while being read.");
            }
            return divisions;
        }
    }

    /// <summary>Estimated frames between a sample the mixer renders now and the device playing it; zero without an output stream.</summary>
    public static unsafe ulong OutputLatencyFrames
    {
        get
        {
            ulong frames;
            AudioInterop.Check(NativeMethods.acacia_audio_clock_get_output_latency_frames((IntPtr)(&frames)), "Audio output latency read failed");
            return frames;
        }
    }

    public static double OutputLatencySeconds => ReadFinite(NativeMethods.acacia_audio_clock_get_output_latency_seconds(), "Audio output latency read failed");
    public static double QuantizeTo(Quantization quantization, byte beatMultiple = 1) => Resolve(quantization, beatMultiple).Seconds;

    internal static void Validate(Quantization quantization, byte beatMultiple)
    {
        if (!Enum.IsDefined(quantization))
            throw new ArgumentOutOfRangeException(nameof(quantization));
        if (quantization == Quantization.NextBeatMultiple)
            ArgumentOutOfRangeException.ThrowIfZero(beatMultiple);
    }

    internal static unsafe (ulong Sample, double Seconds) Resolve(Quantization quantization, byte beatMultiple)
    {
        Validate(quantization, beatMultiple);
        ulong sample;
        double seconds;
        AudioInterop.Check(NativeMethods.acacia_audio_clock_quantize((byte)quantization, beatMultiple, (IntPtr)(&sample), (IntPtr)(&seconds)), "Audio quantization failed");
        return (sample, seconds);
    }

    private static double ReadFinite(double value, string message)
    {
        if (!double.IsFinite(value))
            throw new InvalidOperationException(NativeErrors.Describe(message));
        return value;
    }
}
