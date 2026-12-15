
namespace Acacia.Engine.Networking;

internal static class NetworkPayloadLimits
{
    internal const int MaxTransportFrameBytes = 16 * 1024 * 1024;
    internal const int NativeCodecHeaderBytes = 1 + 1 + 8 + 4;
    internal const int MaxApplicationPayloadBytes =
        MaxTransportFrameBytes - NativeCodecHeaderBytes;
}
