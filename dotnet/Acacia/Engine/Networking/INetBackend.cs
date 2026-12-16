namespace Acacia.Engine.Networking;

internal interface INetBackend : IDisposable
{
    NetworkTransportKind Kind { get; }
    void Tick();
    void Listen(NetworkServerOptions options);
    ConnectionId Connect(NetworkClientOptions options);
    void Disconnect(ConnectionId conn);
    IReadOnlyCollection<ConnectionId> ConnectionsSnapshot();
    void Stop();
    void RegisterSend(ulong typeId, ChannelKind channel);
    void RegisterRecv(ulong typeId, ChannelKind channel);
    void SendBytes(ConnectionId target, ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload);
    void BroadcastBytes(ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload);
    uint RpcSend(ulong typeId, byte targetKind, ulong targetConn, ReadOnlySpan<byte> payload);
    int InboxLen(ulong typeId);
    int InboxNextPayloadLen(ulong typeId);
    int DrainInbox(
        ulong typeId,
        FfiRawIncoming[] records,
        int recordCapacity,
        byte[] payloadBuffer,
        int payloadCapacity,
        out int payloadUsed
    );
    bool TryGetAuthenticatedIdentity(ConnectionId client, out JoinTicketIdentity? identity);
    ConnectionId LocalClientId { get; }
    ulong DroppedEventCount { get; }
}
