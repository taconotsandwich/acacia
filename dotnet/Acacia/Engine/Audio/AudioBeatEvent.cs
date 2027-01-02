namespace Acacia.Engine.Audio;

public readonly record struct AudioBeatEvent(double Beat, int Bar, byte BeatInBar, ulong DspSample);
