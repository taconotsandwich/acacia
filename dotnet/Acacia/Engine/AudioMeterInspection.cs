namespace Acacia.Engine;

public sealed record AudioMeterInspection(uint Channels, IReadOnlyList<float> Peak, IReadOnlyList<float> Rms);
