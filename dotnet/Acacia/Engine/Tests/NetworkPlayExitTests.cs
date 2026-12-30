using Acacia.Engine.CompilerServices;
using Acacia.Engine.Networking;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection("Acacia HTTP")]
public sealed class NetworkPlayExitTests
{
    [Fact]
    public void FailedAdministrativeSessionIsRetainedUntilAbandonRetrySucceeds()
    {
        ManagedServiceStartGate.ResetForTests();
        Assert.True(SessionManager.ResetForPlayExit());
        var backend = new FailingAdministrativeBackend();
        var session = new NetSession(backend);
        NetPump.Register(session);
        SessionManager.ResetDefault(session);
        try
        {
            using NetworkCredentials credentials = NetworkCredentials.JoinTicket(new byte[93]);
            session.StartClient(
                new NetworkClientOptions
                {
                    Endpoint = NetworkEndpoint.WebSocket("127.0.0.1", 7777),
                    Credentials = credentials,
                    CredentialTransportPolicy = NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment,
                }
            );

            Assert.False(SessionManager.QuiesceManagedBackendsForPlayExit());
            Assert.Equal(1, backend.StopCalls);

            Assert.False(SessionManager.ResetForPlayExit());
            Assert.Equal(1, backend.DisposeCalls);
            Assert.False(SessionManager.CanBeginPlayGeneration);
            Assert.False(SessionManager.TryGetExistingDefault(out _));
            Assert.True(NetPump.IsEmpty);

            Assert.True(SessionManager.QuiesceManagedBackendsForPlayExit());
            Assert.True(SessionManager.ResetForPlayExit());
            Assert.Equal(2, backend.DisposeCalls);
            Assert.True(SessionManager.CanBeginPlayGeneration);
            Assert.True(NetPump.IsEmpty);
        }
        finally
        {
            SessionManager.ResetForPlayExit();
            SessionManager.ResetForPlayExit();
            ManagedServiceStartGate.ResetForTests();
        }
    }

    [Fact]
    public void RefusedReloadResume_ReopensNetworkSessionAfterQuiesceFailure()
    {
        PlayModeRuntime.ResetManagedPlayForTests();
        var backend = new FailingAdministrativeBackend();
        try
        {
            Assert.Equal(0, PlayModeRuntime.InvokeBeginGeneration());
            var session = new NetSession(backend);
            NetPump.Register(session);
            SessionManager.ResetDefault(session);

            using NetworkCredentials credentials = NetworkCredentials.JoinTicket(new byte[93]);
            var options = new NetworkClientOptions
            {
                Endpoint = NetworkEndpoint.WebSocket("127.0.0.1", 7777),
                Credentials = credentials,
                CredentialTransportPolicy = NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment,
            };
            session.StartClient(options);

            Assert.Equal(-1, PlayModeRuntime.InvokeBeginExit());
            Assert.True(ManagedServiceStartGate.IsBlockedForTests);
            session.Tick();
            Assert.Equal(0, backend.TickCalls);
            Assert.Throws<InvalidOperationException>(() => session.StartClient(options));

            Assert.Equal(0, PlayModeRuntime.InvokeResumeGeneration());
            Assert.True(ManagedServiceStartGate.IsActive);
            Assert.False(ManagedServiceStartGate.IsBlockedForTests);
            session.Tick();
            Assert.Equal(1, backend.TickCalls);
        }
        finally
        {
            // FailingAdministrativeBackend throws on its first Dispose call; reset twice so cleanup drains it.
            SessionManager.ResetForPlayExit();
            SessionManager.ResetForPlayExit();
            PlayModeRuntime.ResetManagedPlayForTests();
        }
    }

    private sealed class FailingAdministrativeBackend : INetBackend
    {
        public int StopCalls { get; private set; }
        public int DisposeCalls { get; private set; }
        public int TickCalls { get; private set; }

        public NetworkTransportKind Kind => NetworkTransportKind.WebSocket;
        public ConnectionId LocalClientId => ConnectionId.None;
        public ulong DroppedEventCount => 0;

        public void Tick() => TickCalls++;

        public void Listen(NetworkServerOptions options) { }

        public ConnectionId Connect(NetworkClientOptions options) => new(1);

        public void Disconnect(ConnectionId conn) { }

        public IReadOnlyCollection<ConnectionId> ConnectionsSnapshot() => Array.Empty<ConnectionId>();

        public bool TryGetAuthenticatedIdentity(ConnectionId client, out JoinTicketIdentity? identity)
        {
            identity = null;
            return false;
        }

        public void Stop()
        {
            StopCalls++;
            if (StopCalls == 1)
                throw new NetException("injected quiesce failure", NetError.Transport);
        }

        public void RegisterSend(ulong typeId, ChannelKind channel) { }

        public void RegisterRecv(ulong typeId, ChannelKind channel) { }

        public void SendBytes(ConnectionId target, ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload) { }

        public void BroadcastBytes(ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload) { }

        public int InboxLen(ulong typeId) => 0;

        public int InboxNextPayloadLen(ulong typeId) => 0;

        public int DrainInbox(
            ulong typeId,
            FfiRawIncoming[] records,
            int recordCapacity,
            byte[] payloadBuffer,
            int payloadCapacity,
            out int payloadUsed
        )
        {
            payloadUsed = 0;
            return 0;
        }

        public void Dispose()
        {
            DisposeCalls++;
            if (DisposeCalls == 1)
                throw new InvalidOperationException("injected abandon failure");
        }
    }
}
