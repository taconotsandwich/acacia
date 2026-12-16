namespace Acacia.Engine;

internal readonly record struct ScriptCachedDynamicMetadata(
    ScriptDynamicEncoding Encoding,
    ScriptDynamicFieldFlags Flags,
    ulong Revision
);
