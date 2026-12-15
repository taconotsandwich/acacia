namespace Acacia.Engine;

public sealed record AudioProcessorsInspection(
    IReadOnlyList<AudioProcessorInspection> Factories,
    IReadOnlyList<AudioPluginInspection> Plugins
);
