
namespace Acacia.Engine;

[Flags]
internal enum ScriptPacketFlags : ushort
{
    None = 0,
    Response = 1,
    ResetCaches = 2,
    Unchanged = 4,
    Fatal = 8,
}
