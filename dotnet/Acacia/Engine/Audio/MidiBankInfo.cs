namespace Acacia.Engine.Audio;

public readonly record struct MidiBankInfo(ulong DecodedBytes, uint SampleCount, uint InstrumentCount);
