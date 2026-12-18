namespace Acacia.Engine.Audio;

public readonly record struct AudioGranularStatus(double PlayheadSeconds, uint ActiveGrains, ulong DroppedGrains);
