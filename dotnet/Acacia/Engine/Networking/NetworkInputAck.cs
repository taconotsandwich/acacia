namespace Acacia.Engine.Networking;

/// <summary>The input confirmed by the complete script state applied in the same snapshot.</summary>
public readonly record struct NetworkInputAck(ulong SnapshotSequence, uint Sequence, ulong ServerTick);
