namespace Acacia.Engine.Audio;

public readonly record struct MidiBankInfo(long DecodedBytes, int SampleCount, int InstrumentCount);
