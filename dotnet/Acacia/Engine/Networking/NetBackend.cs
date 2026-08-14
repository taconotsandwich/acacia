using System.Buffers.Binary;
using System.Collections.Generic;
using System.Net;
using System.Net.Sockets;
using System.Net.WebSockets;
using System.Runtime.CompilerServices;
using System.Runtime.ExceptionServices;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine.Networking;

internal static class NetworkPayloadLimits
{
    internal const int MaxTransportFrameBytes = 16 * 1024 * 1024;
    internal const int NativeCodecHeaderBytes = 1 + 1 + 8 + 4;
    internal const int MaxApplicationPayloadBytes =
        MaxTransportFrameBytes - NativeCodecHeaderBytes;
}

internal interface INetBackend : IDisposable
{
    NetworkTransportKind Kind { get; }
    void Tick();
    void Listen(NetworkServerOptions options);
    ClientId Connect(NetworkClientOptions options);
    void Disconnect(ClientId conn);
    IReadOnlyCollection<ClientId> ConnectionsSnapshot();
    void Stop();
    void RegisterSend(ulong typeId, ChannelKind channel);
    void RegisterRecv(ulong typeId, ChannelKind channel);
    void SendBytes(ClientId target, ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload);
    void BroadcastBytes(ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload);
    uint RpcSend(ulong typeId, byte targetKind, ulong targetConn, ReadOnlySpan<byte> payload);
    int DrainEvents(Span<FfiNetEvent> destination);
    int InboxLen(ulong typeId);
    int InboxNextPayloadLen(ulong typeId);
    int DrainInbox(
        ulong typeId,
        FfiRawIncoming[] records,
        int recordCapacity,
        byte[] payloadBuffer,
        int payloadCapacity,
        out int payloadUsed);
    bool TryGetAuthenticatedIdentity(ClientId client, out JoinTicketIdentity? identity);
    ClientId LocalClientId { get; }
    ulong DroppedEventCount { get; }
}

internal interface INativeNetBackendLifecycle
{
    void Stop();
    void RevokeValidator(ulong validatorLease);
}

internal sealed class NativeNetBackendLifecycle : INativeNetBackendLifecycle
{
    internal static readonly NativeNetBackendLifecycle Instance = new();

    private NativeNetBackendLifecycle()
    {
    }

    public void Stop()
    {
        uint status = NativeMethods.acacia_net_stop();
        NetStatus.ThrowIfError(status, "acacia_net_stop");
    }

    public void RevokeValidator(ulong validatorLease)
    {
        uint status = NativeMethods.acacia_net_managed_validator_revoke_v1(validatorLease);
        NetStatus.ThrowIfError(status, "acacia_net_managed_validator_revoke_v1");
    }
}
