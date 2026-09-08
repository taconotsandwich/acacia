namespace Acacia.Engine;

public readonly record struct AudioBeatEvent(double Beat, uint Bar, byte BeatInBar, double DspTime);
