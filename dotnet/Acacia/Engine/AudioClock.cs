namespace Acacia.Engine;

/// <summary>Musical grid boundary for quantization, mirroring Rust <c>Quantization</c>.</summary>
public readonly record struct Quantization
{
    private const byte KindImmediate = 0;
    private const byte KindNextBeat = 1;
    private const byte KindNextHalfBeat = 2;
    private const byte KindNextBar = 3;
    private const byte KindNextBeatMultiple = 4;
    private const byte KindNextWholeNote = 5;
    private const byte KindNextHalfNote = 6;
    private const byte KindNextQuarterNote = 7;
    private const byte KindNextEighthNote = 8;
    private const byte KindNextSixteenthNote = 9;
    private const byte KindNextThirtySecondNote = 10;
    private const byte KindNextDottedWholeNote = 11;
    private const byte KindNextDottedHalfNote = 12;
    private const byte KindNextDottedQuarterNote = 13;
    private const byte KindNextDottedEighthNote = 14;
    private const byte KindNextDottedSixteenthNote = 15;
    private const byte KindNextDottedThirtySecondNote = 16;
    private const byte KindNextWholeNoteTriplet = 17;
    private const byte KindNextHalfNoteTriplet = 18;
    private const byte KindNextQuarterNoteTriplet = 19;
    private const byte KindNextEighthNoteTriplet = 20;
    private const byte KindNextSixteenthNoteTriplet = 21;
    private const byte KindNextThirtySecondNoteTriplet = 22;
    private const byte KindNextTick = 23;
    private const byte KindNextNoteDivision = 24;

    private readonly byte _kind;
    private readonly byte _multiple;

    private Quantization(byte kind, byte multiple = 0)
    {
        _kind = kind;
        _multiple = multiple;
    }

    public static Quantization Immediate => default;
    public static Quantization NextBeat => new(KindNextBeat);
    public static Quantization NextHalfBeat => new(KindNextHalfBeat);
    public static Quantization NextBar => new(KindNextBar);
    public static Quantization NextBeatMultiple(byte multiple)
    {
        ArgumentOutOfRangeException.ThrowIfZero(multiple);
        return new(KindNextBeatMultiple, multiple);
    }
    public static Quantization NextWholeNote => new(KindNextWholeNote);
    public static Quantization NextHalfNote => new(KindNextHalfNote);
    public static Quantization NextQuarterNote => new(KindNextQuarterNote);
    public static Quantization NextEighthNote => new(KindNextEighthNote);
    public static Quantization NextSixteenthNote => new(KindNextSixteenthNote);
    public static Quantization NextThirtySecondNote => new(KindNextThirtySecondNote);
    public static Quantization NextDottedWholeNote => new(KindNextDottedWholeNote);
    public static Quantization NextDottedHalfNote => new(KindNextDottedHalfNote);
    public static Quantization NextDottedQuarterNote => new(KindNextDottedQuarterNote);
    public static Quantization NextDottedEighthNote => new(KindNextDottedEighthNote);
    public static Quantization NextDottedSixteenthNote => new(KindNextDottedSixteenthNote);
    public static Quantization NextDottedThirtySecondNote => new(KindNextDottedThirtySecondNote);
    public static Quantization NextWholeNoteTriplet => new(KindNextWholeNoteTriplet);
    public static Quantization NextHalfNoteTriplet => new(KindNextHalfNoteTriplet);
    public static Quantization NextQuarterNoteTriplet => new(KindNextQuarterNoteTriplet);
    public static Quantization NextEighthNoteTriplet => new(KindNextEighthNoteTriplet);
    public static Quantization NextSixteenthNoteTriplet => new(KindNextSixteenthNoteTriplet);
    public static Quantization NextThirtySecondNoteTriplet => new(KindNextThirtySecondNoteTriplet);
    /// <summary>The grid selected by AudioClock.TicksPerQuarterNote (default 480).</summary>
    public static Quantization NextTick => new(KindNextTick);
    /// <summary>One whole note divided into the supplied nonzero multiple.</summary>
    public static Quantization NextNoteDivision(byte division)
    {
        ArgumentOutOfRangeException.ThrowIfZero(division);
        return new(KindNextNoteDivision, division);
    }

    internal byte WireKind => _kind;
    internal byte WireMultiple => _kind is KindNextBeatMultiple or KindNextNoteDivision ? _multiple : (byte)1;
    internal bool HasMultiple => _kind is KindNextBeatMultiple or KindNextNoteDivision;

    internal string SerdeTypeName => _kind switch
    {
        KindImmediate => "immediate",
        KindNextBeat => "next_beat",
        KindNextHalfBeat => "next_half_beat",
        KindNextBar => "next_bar",
        KindNextBeatMultiple => "next_beat_multiple",
        KindNextWholeNote => "next_whole_note",
        KindNextHalfNote => "next_half_note",
        KindNextQuarterNote => "next_quarter_note",
        KindNextEighthNote => "next_eighth_note",
        KindNextSixteenthNote => "next_sixteenth_note",
        KindNextThirtySecondNote => "next_thirty_second_note",
        KindNextDottedWholeNote => "next_dotted_whole_note",
        KindNextDottedHalfNote => "next_dotted_half_note",
        KindNextDottedQuarterNote => "next_dotted_quarter_note",
        KindNextDottedEighthNote => "next_dotted_eighth_note",
        KindNextDottedSixteenthNote => "next_dotted_sixteenth_note",
        KindNextDottedThirtySecondNote => "next_dotted_thirty_second_note",
        KindNextWholeNoteTriplet => "next_whole_note_triplet",
        KindNextHalfNoteTriplet => "next_half_note_triplet",
        KindNextQuarterNoteTriplet => "next_quarter_note_triplet",
        KindNextEighthNoteTriplet => "next_eighth_note_triplet",
        KindNextSixteenthNoteTriplet => "next_sixteenth_note_triplet",
        KindNextThirtySecondNoteTriplet => "next_thirty_second_note_triplet",
        KindNextTick => "next_tick",
        KindNextNoteDivision => "next_note_division",
        _ => throw new ArgumentOutOfRangeException(nameof(_kind)),
    };

    internal static Quantization FromWire(byte kind, byte multiple)
    {
        if (kind > KindNextNoteDivision)
            throw new InvalidOperationException($"Native audio returned an unknown quantization kind {kind}.");
        if (kind is KindNextBeatMultiple or KindNextNoteDivision)
        {
            if (multiple == 0)
                throw new InvalidOperationException("Native audio returned a zero quantization multiple.");
            return new(kind, multiple);
        }
        return new(kind);
    }

    internal void Validate(string paramName)
    {
        if (_kind > KindNextNoteDivision)
            throw new ArgumentOutOfRangeException(paramName);
        if (HasMultiple && _multiple == 0)
            throw new ArgumentOutOfRangeException(paramName);
    }

    public override string ToString() => _kind switch
    {
        KindImmediate => nameof(Immediate),
        KindNextBeat => nameof(NextBeat),
        KindNextHalfBeat => nameof(NextHalfBeat),
        KindNextBar => nameof(NextBar),
        KindNextBeatMultiple => $"{nameof(NextBeatMultiple)}({_multiple})",
        KindNextWholeNote => nameof(NextWholeNote),
        KindNextHalfNote => nameof(NextHalfNote),
        KindNextQuarterNote => nameof(NextQuarterNote),
        KindNextEighthNote => nameof(NextEighthNote),
        KindNextSixteenthNote => nameof(NextSixteenthNote),
        KindNextThirtySecondNote => nameof(NextThirtySecondNote),
        KindNextDottedWholeNote => nameof(NextDottedWholeNote),
        KindNextDottedHalfNote => nameof(NextDottedHalfNote),
        KindNextDottedQuarterNote => nameof(NextDottedQuarterNote),
        KindNextDottedEighthNote => nameof(NextDottedEighthNote),
        KindNextDottedSixteenthNote => nameof(NextDottedSixteenthNote),
        KindNextDottedThirtySecondNote => nameof(NextDottedThirtySecondNote),
        KindNextWholeNoteTriplet => nameof(NextWholeNoteTriplet),
        KindNextHalfNoteTriplet => nameof(NextHalfNoteTriplet),
        KindNextQuarterNoteTriplet => nameof(NextQuarterNoteTriplet),
        KindNextEighthNoteTriplet => nameof(NextEighthNoteTriplet),
        KindNextSixteenthNoteTriplet => nameof(NextSixteenthNoteTriplet),
        KindNextThirtySecondNoteTriplet => nameof(NextThirtySecondNoteTriplet),
        KindNextTick => nameof(NextTick),
        KindNextNoteDivision => $"{nameof(NextNoteDivision)}({_multiple})",
        _ => $"Quantization({_kind}, {_multiple})",
    };
}

public static class AudioClock
{
    /// <summary>Retain the next position on a grid, inclusive of now. It follows
    /// tempo changes until first rendered use. Immediate is not a musical grid.</summary>
    public static unsafe AudioSchedule ScheduleQuantized(Quantization quantization)
    {
        Validate(quantization);
        if (quantization == Quantization.Immediate) throw new ArgumentOutOfRangeException(nameof(quantization));
        ulong handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_clock_schedule_quantized(
                quantization.WireKind, quantization.WireMultiple, (IntPtr)(&handle)),
            "Quantized schedule creation failed");
        return new AudioSchedule(handle);
    }

    /// <summary>Retain a beat position that follows tempo changes until its
    /// first rendered use. Absolute sample schedules remain fixed.</summary>
    public static unsafe AudioSchedule ScheduleBeat(double beat)
    {
        AudioGuards.RequireNonNegative(beat, nameof(beat));
        ulong handle;
        AudioInterop.Check(NativeMethods.acacia_audio_clock_schedule_beat(beat, (IntPtr)(&handle)), "Musical schedule creation failed");
        return new AudioSchedule(handle);
    }

    /// <summary>Nonzero ticks per quarter note for NextTick, default 480. Changes affect future quantization and subscriptions; resolved DSP samples remain fixed. Dense ticks can share a DSP sample.</summary>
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

    /// <summary>Follow the same origin-anchored grid as QuantizeTo. Tempo, meter and tick-resolution changes affect future notices. Immediate is not a grid.</summary>
    public static void SubscribeSubdivision(Quantization quantization)
    {
        Validate(quantization);
        if (quantization == Quantization.Immediate) throw new ArgumentOutOfRangeException(nameof(quantization));
        AudioInterop.Check(
            NativeMethods.acacia_audio_clock_subscribe_subdivision(quantization.WireKind, quantization.WireMultiple),
            "Audio subdivision change failed");
    }

    public static void UnsubscribeSubdivision(Quantization quantization)
    {
        Validate(quantization);
        AudioInterop.Check(
            NativeMethods.acacia_audio_clock_unsubscribe_subdivision(quantization.WireKind, quantization.WireMultiple),
            "Audio subdivision change failed");
    }

    /// <summary>The subscribed musical grids, ordered by kind and multiple.</summary>
    public static unsafe Quantization[] Subdivisions
    {
        get
        {
            int count = NativeMethods.acacia_audio_clock_get_subdivisions(IntPtr.Zero, 0);
            if (count < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio subdivision read failed"));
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

    /// <summary>Original clock notices omitted when catch-up exceeds 4096 per update; the latest notices are retained. Excludes later Rust/managed queue overflow.</summary>
    public static unsafe ulong DroppedNotices
    {
        get
        {
            ulong count;
            AudioInterop.Check(NativeMethods.acacia_audio_clock_get_dropped_notices((IntPtr)(&count)), "Clock notice count read failed");
            return count;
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
    public static double QuantizeTo(Quantization quantization) => Resolve(quantization).Seconds;

    internal static void Validate(Quantization quantization) => quantization.Validate(nameof(quantization));

    internal static unsafe (ulong Sample, double Seconds) Resolve(Quantization quantization)
    {
        Validate(quantization);
        ulong sample;
        double seconds;
        AudioInterop.Check(
            NativeMethods.acacia_audio_clock_quantize(
                quantization.WireKind, quantization.WireMultiple, (IntPtr)(&sample), (IntPtr)(&seconds)),
            "Audio quantization failed");
        return (sample, seconds);
    }

    private static double ReadFinite(double value, string message)
    {
        if (!double.IsFinite(value))
            throw new InvalidOperationException(NativeErrors.Describe(message));
        return value;
    }
}
