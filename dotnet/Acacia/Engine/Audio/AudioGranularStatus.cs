namespace Acacia.Engine.Audio;

public readonly record struct AudioGranularStatus(double PlayheadSeconds, int ActiveGrains, long DroppedGrains);
