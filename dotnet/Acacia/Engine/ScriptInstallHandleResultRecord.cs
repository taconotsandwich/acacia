
namespace Acacia.Engine;

internal readonly record struct ScriptInstallHandleResultRecord(
    ulong WinnerHandle,
    ulong GraphRevision,
    ScriptInstallHandleResultFlags Flags);
