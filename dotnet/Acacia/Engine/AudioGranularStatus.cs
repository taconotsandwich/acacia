namespace Acacia.Engine;

public readonly record struct AudioGranularStatus(double PlayheadSeconds, uint ActiveGrains, ulong DroppedGrains);
