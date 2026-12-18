namespace Acacia.Engine.Audio;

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
