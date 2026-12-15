namespace Acacia.Engine;

public readonly record struct AudioGraphNodePin(string Name, AudioGraphSignal Signal, bool Required);
