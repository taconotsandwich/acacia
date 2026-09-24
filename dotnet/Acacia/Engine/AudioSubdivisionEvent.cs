namespace Acacia.Engine;

public readonly record struct AudioSubdivisionEvent(byte Division, uint Index, uint Bar, double Beat, double DspTime);
