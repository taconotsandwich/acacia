namespace Acacia.Engine;

public readonly record struct AudioSubdivisionEvent(AudioQuantization Grid, uint Index, uint Bar, double Beat, double DspTime);
