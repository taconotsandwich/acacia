namespace Acacia.Engine;

internal sealed record AudioPluginInspection(ulong Id, string Name, string Path, IReadOnlyList<ulong> Processors);
