namespace Acacia.Engine;

public readonly record struct AudioDeviceUpdate(AudioDeviceInfo Previous, AudioDeviceInfo Current);
