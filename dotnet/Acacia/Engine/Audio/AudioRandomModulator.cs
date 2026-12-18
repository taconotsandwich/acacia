namespace Acacia.Engine.Audio;

/// <summary>
/// Seeded sample-and-hold signal between Min and Max (0..16, or -16..16 for addition, pan, transposition or effect
/// parameters). RateHz zero selects one value for the slot's lifetime.
/// </summary>
public sealed record AudioRandomModulator(float Min, float Max, float RateHz = 0, ulong Seed = 0) : AudioModulator;
