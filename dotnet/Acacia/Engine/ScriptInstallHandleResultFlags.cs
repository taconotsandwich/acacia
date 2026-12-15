
namespace Acacia.Engine;

[Flags]
internal enum ScriptInstallHandleResultFlags : uint
{
    None = 0,
    InstalledCandidate = 1,
    ExistingWinner = 2,
}
