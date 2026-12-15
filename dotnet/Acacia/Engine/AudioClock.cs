namespace Acacia.Engine;

/// <summary>Variant tag for <see cref="Quantization"/>, matching the Rust enum and wire values.</summary>
public enum QuantizationKind : byte
{
    Immediate = 0,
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
    NextTick = 23,
    NextNoteDivision = 24,
}

/// <summary>Musical grid boundary for quantization, mirroring Rust <c>Quantization</c>.</summary>
public readonly record struct Quantization
{
    private readonly QuantizationKind _kind;
    private readonly byte _multiple;

    private Quantization(QuantizationKind kind, byte multiple = 0)
    {
        _kind = kind;
        _multiple = multiple;
    }

    public QuantizationKind Kind => _kind;

    /// <summary>Beat multiple carried by <see cref="QuantizationKind.NextBeatMultiple"/>.</summary>
    public byte Multiple => _kind == QuantizationKind.NextBeatMultiple
        ? _multiple
        : throw new InvalidOperationException($"Quantization.{_kind} does not carry a beat multiple.");

    /// <summary>Note division carried by <see cref="QuantizationKind.NextNoteDivision"/>.</summary>
    public byte Division => _kind == QuantizationKind.NextNoteDivision
        ? _multiple
        : throw new InvalidOperationException($"Quantization.{_kind} does not carry a note division.");

    public static Quantization Immediate => default;
    public static Quantization NextBeat => new(QuantizationKind.NextBeat);
    public static Quantization NextHalfBeat => new(QuantizationKind.NextHalfBeat);
    public static Quantization NextBar => new(QuantizationKind.NextBar);
    public static Quantization NextBeatMultiple(byte multiple)
    {
        ArgumentOutOfRangeException.ThrowIfZero(multiple);
        return new(QuantizationKind.NextBeatMultiple, multiple);
    }
    public static Quantization NextWholeNote => new(QuantizationKind.NextWholeNote);
    public static Quantization NextHalfNote => new(QuantizationKind.NextHalfNote);
    public static Quantization NextQuarterNote => new(QuantizationKind.NextQuarterNote);
    public static Quantization NextEighthNote => new(QuantizationKind.NextEighthNote);
    public static Quantization NextSixteenthNote => new(QuantizationKind.NextSixteenthNote);
    public static Quantization NextThirtySecondNote => new(QuantizationKind.NextThirtySecondNote);
    public static Quantization NextDottedWholeNote => new(QuantizationKind.NextDottedWholeNote);
    public static Quantization NextDottedHalfNote => new(QuantizationKind.NextDottedHalfNote);
    public static Quantization NextDottedQuarterNote => new(QuantizationKind.NextDottedQuarterNote);
    public static Quantization NextDottedEighthNote => new(QuantizationKind.NextDottedEighthNote);
    public static Quantization NextDottedSixteenthNote => new(QuantizationKind.NextDottedSixteenthNote);
    public static Quantization NextDottedThirtySecondNote => new(QuantizationKind.NextDottedThirtySecondNote);
    public static Quantization NextWholeNoteTriplet => new(QuantizationKind.NextWholeNoteTriplet);
    public static Quantization NextHalfNoteTriplet => new(QuantizationKind.NextHalfNoteTriplet);
    public static Quantization NextQuarterNoteTriplet => new(QuantizationKind.NextQuarterNoteTriplet);
    public static Quantization NextEighthNoteTriplet => new(QuantizationKind.NextEighthNoteTriplet);
    public static Quantization NextSixteenthNoteTriplet => new(QuantizationKind.NextSixteenthNoteTriplet);
    public static Quantization NextThirtySecondNoteTriplet => new(QuantizationKind.NextThirtySecondNoteTriplet);
    /// <summary>The grid selected by AudioClock.TicksPerQuarterNote (default 480).</summary>
    public static Quantization NextTick => new(QuantizationKind.NextTick);
    /// <summary>One whole note divided into the supplied nonzero multiple.</summary>
    public static Quantization NextNoteDivision(byte division)
    {
        ArgumentOutOfRangeException.ThrowIfZero(division);
        return new(QuantizationKind.NextNoteDivision, division);
    }

    internal byte WireKind => (byte)_kind;
    internal byte WireMultiple => HasMultiple ? _multiple : (byte)1;
    internal bool HasMultiple => _kind is QuantizationKind.NextBeatMultiple or QuantizationKind.NextNoteDivision;

    internal string SerdeTypeName => _kind switch
    {
        QuantizationKind.Immediate => "immediate",
        QuantizationKind.NextBeat => "next_beat",
        QuantizationKind.NextHalfBeat => "next_half_beat",
        QuantizationKind.NextBar => "next_bar",
        QuantizationKind.NextBeatMultiple => "next_beat_multiple",
        QuantizationKind.NextWholeNote => "next_whole_note",
        QuantizationKind.NextHalfNote => "next_half_note",
        QuantizationKind.NextQuarterNote => "next_quarter_note",
        QuantizationKind.NextEighthNote => "next_eighth_note",
        QuantizationKind.NextSixteenthNote => "next_sixteenth_note",
        QuantizationKind.NextThirtySecondNote => "next_thirty_second_note",
        QuantizationKind.NextDottedWholeNote => "next_dotted_whole_note",
        QuantizationKind.NextDottedHalfNote => "next_dotted_half_note",
        QuantizationKind.NextDottedQuarterNote => "next_dotted_quarter_note",
        QuantizationKind.NextDottedEighthNote => "next_dotted_eighth_note",
        QuantizationKind.NextDottedSixteenthNote => "next_dotted_sixteenth_note",
        QuantizationKind.NextDottedThirtySecondNote => "next_dotted_thirty_second_note",
        QuantizationKind.NextWholeNoteTriplet => "next_whole_note_triplet",
        QuantizationKind.NextHalfNoteTriplet => "next_half_note_triplet",
        QuantizationKind.NextQuarterNoteTriplet => "next_quarter_note_triplet",
        QuantizationKind.NextEighthNoteTriplet => "next_eighth_note_triplet",
        QuantizationKind.NextSixteenthNoteTriplet => "next_sixteenth_note_triplet",
        QuantizationKind.NextThirtySecondNoteTriplet => "next_thirty_second_note_triplet",
        QuantizationKind.NextTick => "next_tick",
        QuantizationKind.NextNoteDivision => "next_note_division",
        _ => throw new ArgumentOutOfRangeException(nameof(_kind)),
    };

    internal static Quantization FromWire(byte kind, byte multiple)
    {
        if (kind > (byte)QuantizationKind.NextNoteDivision)
            throw new InvalidOperationException($"Native audio returned an unknown quantization kind {kind}.");
        var variant = (QuantizationKind)kind;
        if (variant is QuantizationKind.NextBeatMultiple or QuantizationKind.NextNoteDivision)
        {
            if (multiple == 0)
                throw new InvalidOperationException("Native audio returned a zero quantization multiple.");
            return new(variant, multiple);
        }
        return new(variant);
    }

    internal void Validate(string paramName)
    {
        if ((byte)_kind > (byte)QuantizationKind.NextNoteDivision)
            throw new ArgumentOutOfRangeException(paramName);
        if (HasMultiple && _multiple == 0)
            throw new ArgumentOutOfRangeException(paramName);
    }

    public override string ToString() => _kind switch
    {
        QuantizationKind.Immediate => nameof(Immediate),
        QuantizationKind.NextBeat => nameof(NextBeat),
        QuantizationKind.NextHalfBeat => nameof(NextHalfBeat),
        QuantizationKind.NextBar => nameof(NextBar),
        QuantizationKind.NextBeatMultiple => $"{nameof(NextBeatMultiple)}({_multiple})",
        QuantizationKind.NextWholeNote => nameof(NextWholeNote),
        QuantizationKind.NextHalfNote => nameof(NextHalfNote),
        QuantizationKind.NextQuarterNote => nameof(NextQuarterNote),
        QuantizationKind.NextEighthNote => nameof(NextEighthNote),
        QuantizationKind.NextSixteenthNote => nameof(NextSixteenthNote),
        QuantizationKind.NextThirtySecondNote => nameof(NextThirtySecondNote),
        QuantizationKind.NextDottedWholeNote => nameof(NextDottedWholeNote),
        QuantizationKind.NextDottedHalfNote => nameof(NextDottedHalfNote),
        QuantizationKind.NextDottedQuarterNote => nameof(NextDottedQuarterNote),
        QuantizationKind.NextDottedEighthNote => nameof(NextDottedEighthNote),
        QuantizationKind.NextDottedSixteenthNote => nameof(NextDottedSixteenthNote),
        QuantizationKind.NextDottedThirtySecondNote => nameof(NextDottedThirtySecondNote),
        QuantizationKind.NextWholeNoteTriplet => nameof(NextWholeNoteTriplet),
        QuantizationKind.NextHalfNoteTriplet => nameof(NextHalfNoteTriplet),
        QuantizationKind.NextQuarterNoteTriplet => nameof(NextQuarterNoteTriplet),
        QuantizationKind.NextEighthNoteTriplet => nameof(NextEighthNoteTriplet),
        QuantizationKind.NextSixteenthNoteTriplet => nameof(NextSixteenthNoteTriplet),
        QuantizationKind.NextThirtySecondNoteTriplet => nameof(NextThirtySecondNoteTriplet),
        QuantizationKind.NextTick => nameof(NextTick),
        QuantizationKind.NextNoteDivision => $"{nameof(NextNoteDivision)}({_multiple})",
        _ => $"Quantization({(byte)_kind}, {_multiple})",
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
