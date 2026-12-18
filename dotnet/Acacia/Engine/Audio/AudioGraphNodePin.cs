namespace Acacia.Engine.Audio;

public readonly record struct AudioGraphNodePin(string Name, AudioGraphSignal Signal, bool Required);
