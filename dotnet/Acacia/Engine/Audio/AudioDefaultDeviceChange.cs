namespace Acacia.Engine.Audio;

public readonly record struct AudioDefaultDeviceChange(string? Previous, string? Current);
