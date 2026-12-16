namespace Acacia.Engine;

/// <summary>Snapshot of a single clock's state in the engine clock table.</summary>
internal readonly record struct ClockState(float Scale, bool Paused, float DeltaSeconds, double ElapsedSeconds);
