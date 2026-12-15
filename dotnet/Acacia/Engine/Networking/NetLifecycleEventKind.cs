
namespace Acacia.Engine.Networking;

internal enum NetLifecycleEventKind : byte
{
    Connected = 0,
    Disconnected = 1,
    Error = 2,
}
