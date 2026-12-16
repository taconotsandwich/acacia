namespace Acacia.Engine.Networking;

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
    bool TryGetAuthenticatedIdentity(ClientId client, out JoinTicketIdentity? identity);
    ClientId LocalClientId { get; }
    ulong DroppedEventCount { get; }
}
