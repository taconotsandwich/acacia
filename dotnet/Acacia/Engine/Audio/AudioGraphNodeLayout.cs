namespace Acacia.Engine.Audio;

public sealed record AudioGraphNodeLayout(
    uint Id,
    IReadOnlyList<AudioGraphNodePin> Inputs,
    IReadOnlyList<AudioGraphNodePin> Outputs
);
