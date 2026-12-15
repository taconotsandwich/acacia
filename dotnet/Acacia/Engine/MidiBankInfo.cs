namespace Acacia.Engine;

public readonly record struct MidiBankInfo(ulong DecodedBytes, uint SampleCount, uint InstrumentCount);
