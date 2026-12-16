namespace Acacia.Engine;

internal sealed record AudioMeterInspection(uint Channels, IReadOnlyList<float> Peak, IReadOnlyList<float> Rms);
