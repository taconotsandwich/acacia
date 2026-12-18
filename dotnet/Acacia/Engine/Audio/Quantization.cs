namespace Acacia.Engine.Audio;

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
    public byte Multiple =>
        _kind == QuantizationKind.NextBeatMultiple
            ? _multiple
            : throw new InvalidOperationException($"Quantization.{_kind} does not carry a beat multiple.");

    /// <summary>Note division carried by <see cref="QuantizationKind.NextNoteDivision"/>.</summary>
    public byte Division =>
        _kind == QuantizationKind.NextNoteDivision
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

    internal string SerdeTypeName =>
        _kind switch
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

    public override string ToString() =>
        _kind switch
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
