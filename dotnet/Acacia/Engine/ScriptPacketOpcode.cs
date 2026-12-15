
namespace Acacia.Engine;

internal enum ScriptPacketOpcode : ushort
{
    Fetch = 0x0001,
    PatchNonReference = 0x0002,
    InstallHandles = 0x0003,
    Prepare = 0x0010,
    FetchPrepared = 0x0011,
    Commit = 0x0012,
    Abort = 0x0013,
    DispatchPhase = 0x8001,
    DispatchControl = 0x8002,
}
