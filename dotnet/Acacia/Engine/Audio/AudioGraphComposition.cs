namespace Acacia.Engine.Audio;

public sealed record AudioGraphComposition(
    IReadOnlyDictionary<string, AudioGraphPin> Outputs,
    IReadOnlyDictionary<string, string> Inputs,
    IReadOnlyDictionary<uint, uint> Nodes
);
