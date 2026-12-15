
namespace Acacia.Engine.Networking;

internal interface IManagedNetEventSource
{
    int DrainEvents(Span<NetLifecycleEvent> destination);
}
