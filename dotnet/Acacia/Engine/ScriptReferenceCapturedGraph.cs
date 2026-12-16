namespace Acacia.Engine;

internal sealed record ScriptReferenceCapturedGraph(
    ulong EncodedRoot,
    ulong ExternalTableOwnerId,
    ScriptReferenceCapturedNode[] Nodes
);
