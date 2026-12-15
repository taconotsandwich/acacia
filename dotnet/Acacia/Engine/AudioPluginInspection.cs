namespace Acacia.Engine;

public sealed record AudioPluginInspection(ulong Id, string Name, string Path, IReadOnlyList<ulong> Processors);
