namespace Acacia.Engine.Audio;

public readonly record struct AudioGraphInterfacePin(string Name, AudioGraphSignal Signal, AudioGraphPin Source);
