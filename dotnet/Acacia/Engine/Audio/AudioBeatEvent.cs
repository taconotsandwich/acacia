namespace Acacia.Engine.Audio;

public readonly record struct AudioBeatEvent(double Beat, uint Bar, byte BeatInBar, ulong DspSample);
