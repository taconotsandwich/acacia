namespace Acacia.Engine;

public readonly record struct AudioGraphInterfacePin(string Name, AudioGraphSignal Signal, AudioGraphPin Source);
