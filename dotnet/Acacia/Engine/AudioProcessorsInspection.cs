namespace Acacia.Engine;

internal sealed record AudioProcessorsInspection(
    IReadOnlyList<AudioProcessorInspection> Factories,
    IReadOnlyList<AudioPluginInspection> Plugins
);
