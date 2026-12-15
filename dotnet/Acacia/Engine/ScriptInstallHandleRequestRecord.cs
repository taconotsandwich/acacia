
namespace Acacia.Engine;

internal readonly record struct ScriptInstallHandleRequestRecord(
    ScriptOwnerKey Owner,
    ulong ExpectedGraphRevision,
    ulong CandidateHandle);
