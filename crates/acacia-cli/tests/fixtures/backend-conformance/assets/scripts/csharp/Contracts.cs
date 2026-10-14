using System.Text.Json.Serialization;
using Acacia.Engine;
using Acacia.Engine.Networking;

namespace BackendConformance;

[NetMessage]
public struct ConformancePing : INetMessage
{
    public ulong ClientNonce;
    public uint Sequence;
}

[NetMessage]
public struct ConformancePong : INetMessage
{
    public ulong ClientNonce;
    public uint Sequence;
    public byte Authenticated;
}

[NetMessage]
public struct ConformanceReady : INetMessage
{
    public ulong ClientNonce;
}

[NetMessage]
public struct ConformanceBroadcast : INetMessage
{
    public ulong Generation;
}

public sealed record TicketRequest(ulong ClientNonce);

public sealed record TicketResponse(
    string Ticket,
    string Subject,
    string Audience,
    string PinnedCertificate);

public sealed record EchoRequest(string Value);

public sealed record EchoResponse(string Value);

public sealed record ServiceResponse(string Value);

public sealed record WorldResponse(bool OnWorldThread, ulong ClientNonce);

public sealed record CancelStateResponse(
    int WaitRequestsStarted,
    int CancelledRequests);

public sealed record RestartResponse(ulong RequestedGeneration);

public sealed record StateResponse(
    string InstanceToken,
    ulong HttpGeneration,
    int AuthenticatedSubjects,
    int ReadyClients,
    int AuthenticationFailures,
    int CancelledRequests,
    int ActiveConnections,
    ulong EngineEventsDropped,
    ulong ManagedEventsDropped,
    ulong FrameDecodeErrors,
    ulong TypedDecodeErrors,
    ulong UnknownMessageIds,
    ulong TypedInboxMessagesDropped,
    ulong RawInboxMessagesDropped,
    ulong CommandBackpressure,
    ulong ConnectionsOpened,
    ulong ConnectionsClosed,
    bool Ready);

public sealed record ClientResult(
    bool Succeeded,
    string Subject,
    int Pongs,
    bool TypedHttp,
    bool ServiceInjection,
    bool WorldThread,
    bool BroadcastReceived,
    bool ReplayRejected,
    long ElapsedMilliseconds,
    string? Error);

public sealed record RuntimeClientResult(
    bool Succeeded,
    bool RuntimePump,
    bool ClientRoleObserved,
    bool AuthenticatedPong,
    bool Stopped,
    string? Error);

public sealed record GameplayClientResult(bool Succeeded, bool Observer, int Phase,
    bool Saw100, bool Saw12, bool SawTransfer, bool SawHidden, bool SawReentry, int Destroyed, string? Error);

[JsonSerializable(typeof(GameplayClientResult))]
[JsonSerializable(typeof(GameplayClientOptions))]
[JsonSerializable(typeof(TicketRequest))]
[JsonSerializable(typeof(TicketResponse))]
[JsonSerializable(typeof(EchoRequest))]
[JsonSerializable(typeof(EchoResponse))]
[JsonSerializable(typeof(ServiceResponse))]
[JsonSerializable(typeof(WorldResponse))]
[JsonSerializable(typeof(CancelStateResponse))]
[JsonSerializable(typeof(RestartResponse))]
[JsonSerializable(typeof(StateResponse))]
[JsonSerializable(typeof(ClientResult))]
[JsonSerializable(typeof(RuntimeClientResult))]
internal sealed partial class ConformanceJsonContext : JsonSerializerContext
{
}

internal sealed record GameplayClientOptions(string TicketUrl, string SocketUrl, bool Observer);
