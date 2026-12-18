namespace Acacia.Engine.Audio;

public readonly record struct AudioDeviceUpdate(AudioDeviceInfo Previous, AudioDeviceInfo Current);
