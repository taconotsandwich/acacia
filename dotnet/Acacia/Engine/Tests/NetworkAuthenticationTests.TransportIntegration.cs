using System.Security.Cryptography;
using System.Collections.Concurrent;
using Acacia.Engine;
using Acacia.Engine.Networking;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class NetworkAuthenticationTests
{

    [Fact]
    public async Task WebSocket_ConnectedIsPublishedOnlyAfterAuthenticationAndIdentity()
    {
        int port = PickFreePort();
        byte[] secret = Enumerable.Repeat((byte)0x31, JoinTicketSigningKey.SecretSize).ToArray();
        using JoinTicketSigningKey key = JoinTicketSigningKey.FromBytes(1, secret);
        using JoinTicketIssuer issuer = JoinTicketIssuer.Create(key, Audience);
        using JoinTicketAuthenticator authenticator = JoinTicketAuthenticator.Create(
            key,
            ValidationOptions(Audience));
        using IssuedJoinTicket ticket = issuer.Issue(Guid.NewGuid(), TimeSpan.FromSeconds(30));
        using NetworkCredentials credentials = ticket.CreateCredentials();
        using NetSession server = NetSession.Create();
        using NetSession client = NetSession.Create();
        ClientId identityInsideCallback = ClientId.None;
        client.ClientConnected += _ => identityInsideCallback = client.LocalClientId;

        server.StartServer(NetworkServerOptions.WebSocket(
            (ushort)port,
            authenticator,
            credentialTransportPolicy:
                NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment));
        client.StartClient(NetworkClientOptions.WebSocket(
            NetworkEndpoint.WebSocket("127.0.0.1", (ushort)port),
            credentials,
            NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment));

        for (int i = 0; i < 300 && !identityInsideCallback.IsValid; i++)
        {
            server.Tick();
            client.Tick();
            await Task.Delay(5);
        }

        Assert.True(identityInsideCallback.IsValid);
        Assert.Equal(identityInsideCallback, client.LocalClientId);
        Assert.Single(client.Connections);
        Assert.Single(server.Connections);
        CryptographicOperations.ZeroMemory(secret);
    }

    [Fact]
    public async Task WebSocket_InvalidAndReplayedTicketsNeverBecomeConnections()
    {
        int port = PickFreePort();
        byte[] serverSecret = Enumerable.Repeat((byte)0x41, JoinTicketSigningKey.SecretSize).ToArray();
        byte[] wrongSecret = Enumerable.Repeat((byte)0x42, JoinTicketSigningKey.SecretSize).ToArray();
        using JoinTicketSigningKey serverKey = JoinTicketSigningKey.FromBytes(1, serverSecret);
        using JoinTicketSigningKey wrongKey = JoinTicketSigningKey.FromBytes(1, wrongSecret);
        using JoinTicketAuthenticator authenticator = JoinTicketAuthenticator.Create(
            serverKey,
            ValidationOptions(Audience));
        using JoinTicketIssuer wrongIssuer = JoinTicketIssuer.Create(wrongKey, Audience);
        using IssuedJoinTicket wrongTicket = wrongIssuer.Issue(Guid.NewGuid(), TimeSpan.FromSeconds(30));
        using NetworkCredentials wrongCredentials = wrongTicket.CreateCredentials();
        using NetSession server = NetSession.Create();
        using NetSession rejectedClient = NetSession.Create();
        DisconnectReason? rejectedReason = null;
        rejectedClient.ClientDisconnected += (_, reason) => rejectedReason = reason;

        server.StartServer(NetworkServerOptions.WebSocket(
            (ushort)port,
            authenticator,
            credentialTransportPolicy:
                NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment));
        rejectedClient.StartClient(NetworkClientOptions.WebSocket(
            NetworkEndpoint.WebSocket("127.0.0.1", (ushort)port),
            wrongCredentials,
            NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment));
        for (int i = 0; i < 300 && rejectedReason is null; i++)
        {
            server.Tick();
            rejectedClient.Tick();
            await Task.Delay(5);
        }

        Assert.Equal(DisconnectReason.AuthRejected, rejectedReason);
        Assert.Empty(rejectedClient.Connections);
        Assert.Empty(server.Connections);

        using JoinTicketIssuer validIssuer = JoinTicketIssuer.Create(serverKey, Audience);
        using IssuedJoinTicket validTicket = validIssuer.Issue(Guid.NewGuid(), TimeSpan.FromSeconds(30));
        using NetworkCredentials replayedCredentials = validTicket.CreateCredentials();
        using (var firstClient = NetSession.Create())
        {
            firstClient.StartClient(NetworkClientOptions.WebSocket(
                NetworkEndpoint.WebSocket("127.0.0.1", (ushort)port),
                replayedCredentials,
                NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment));
            for (int i = 0; i < 300 && firstClient.Connections.Count == 0; i++)
            {
                server.Tick();
                firstClient.Tick();
                await Task.Delay(5);
            }
            Assert.Single(firstClient.Connections);
            firstClient.Stop();
        }
        for (int i = 0; i < 100 && server.Connections.Count != 0; i++)
        {
            server.Tick();
            await Task.Delay(5);
        }

        using var replayClient = NetSession.Create();
        DisconnectReason? replayReason = null;
        replayClient.ClientDisconnected += (_, reason) => replayReason = reason;
        replayClient.StartClient(NetworkClientOptions.WebSocket(
            NetworkEndpoint.WebSocket("127.0.0.1", (ushort)port),
            replayedCredentials,
            NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment));
        for (int i = 0; i < 300 && replayReason is null; i++)
        {
            server.Tick();
            replayClient.Tick();
            await Task.Delay(5);
        }

        Assert.Equal(DisconnectReason.AuthRejected, replayReason);
        Assert.Empty(replayClient.Connections);
        Assert.Empty(server.Connections);
        CryptographicOperations.ZeroMemory(serverSecret);
        CryptographicOperations.ZeroMemory(wrongSecret);
    }

    [Fact]
    public void WebSocket_DefaultsAllowPlaintextCredentialsOnlyOnLoopback()
    {
        int port = PickFreePort();
        byte[] secret = Enumerable.Repeat((byte)0x51, JoinTicketSigningKey.SecretSize).ToArray();
        using JoinTicketSigningKey key = JoinTicketSigningKey.FromBytes(1, secret);
        using JoinTicketAuthenticator authenticator = JoinTicketAuthenticator.Create(
            key,
            ValidationOptions(Audience));
        using JoinTicketIssuer issuer = JoinTicketIssuer.Create(key, Audience);
        Guid subject = Guid.NewGuid();
        byte[] claims = [0x10, 0x20, 0x30, 0x40];
        using IssuedJoinTicket ticket = issuer.Issue(subject, TimeSpan.FromSeconds(30), claims);
        using NetworkCredentials credentials = ticket.CreateCredentials();
        NetworkServerOptions server = NetworkServerOptions.WebSocket(
            (ushort)port,
            authenticator);
        NetworkClientOptions localClient = NetworkClientOptions.WebSocket(
            NetworkEndpoint.WebSocket("127.0.0.1", (ushort)port),
            credentials);
        NetworkClientOptions remoteClient = NetworkClientOptions.WebSocket(
            NetworkEndpoint.WebSocket("game.example", (ushort)port),
            credentials);

        Assert.Equal(
            NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment,
            server.CredentialTransportPolicy);
        Assert.Equal(
            NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment,
            localClient.CredentialTransportPolicy);
        Assert.Equal(
            NetworkCredentialTransportPolicy.RequireEncryption,
            remoteClient.CredentialTransportPolicy);
        using NetSession remoteSession = NetSession.Create();
        Assert.Throws<ArgumentException>(() => remoteSession.StartClient(
            NetworkClientOptions.WebSocket(
                NetworkEndpoint.WebSocket("game.example", (ushort)port),
                credentials,
                NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment)));
        CryptographicOperations.ZeroMemory(secret);
    }

    [Fact]
    public async Task WebSocket_CapacityRejectionDoesNotRedeemTheTicket()
    {
        int port = PickFreePort();
        byte[] secret = Enumerable.Repeat((byte)0x61, JoinTicketSigningKey.SecretSize).ToArray();
        using JoinTicketSigningKey key = JoinTicketSigningKey.FromBytes(1, secret);
        using JoinTicketAuthenticator authenticator = JoinTicketAuthenticator.Create(
            key,
            ValidationOptions(Audience));
        using JoinTicketIssuer issuer = JoinTicketIssuer.Create(key, Audience);
        using IssuedJoinTicket ticket = issuer.Issue(Guid.NewGuid(), TimeSpan.FromSeconds(30));
        using NetworkCredentials credentials = ticket.CreateCredentials();
        using var backend = new ManagedWebSocketNetBackend();
        using var server = new NetSession(backend);

        for (int index = 0; index < ManagedWebSocketNetBackend.MaxEventCount; index++)
        {
            Assert.True(backend.TryQueueEvent(
                kind: 2,
                conn: ClientId.None,
                hasConn: false,
                reason: DisconnectReason.Error));
        }

        server.StartServer(NetworkServerOptions.WebSocket(
            (ushort)port,
            authenticator,
            credentialTransportPolicy:
                NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment));
        using (var rejected = NetSession.Create())
        {
            NetError? error = null;
            DisconnectReason? disconnected = null;
            rejected.ConnectionError += (_, value) => error = value;
            rejected.ClientDisconnected += (_, reason) => disconnected = reason;
            rejected.StartClient(NetworkClientOptions.WebSocket(
                NetworkEndpoint.WebSocket("127.0.0.1", (ushort)port),
                credentials,
                NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment));
            for (int index = 0; index < 300 && error is null && disconnected is null; index++)
            {
                rejected.Tick();
                await Task.Delay(5);
            }
            Assert.True(error is not null || disconnected == DisconnectReason.AuthRejected);
            Assert.Empty(backend.ConnectionsSnapshot());
        }

        var drainedEvents = new FfiNetEvent[ManagedWebSocketNetBackend.MaxEventCount];
        Assert.Equal(drainedEvents.Length, backend.DrainEvents(drainedEvents));

        using var accepted = NetSession.Create();
        accepted.StartClient(NetworkClientOptions.WebSocket(
            NetworkEndpoint.WebSocket("127.0.0.1", (ushort)port),
            credentials,
            NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment));
        for (int index = 0; index < 300 && accepted.Connections.Count == 0; index++)
        {
            server.Tick();
            accepted.Tick();
            await Task.Delay(5);
        }

        Assert.Single(accepted.Connections);
        Assert.Single(server.Connections);
        CryptographicOperations.ZeroMemory(secret);
    }

    [Fact]
    public void Quic_ManagedAuthenticatorRejectsReplayAfterNativeRestart()
    {
        int port = PickFreeUdpPort();
        byte[] secret = Enumerable.Repeat((byte)0x71, JoinTicketSigningKey.SecretSize).ToArray();
        using JoinTicketSigningKey key = JoinTicketSigningKey.FromBytes(1, secret);
        using JoinTicketAuthenticator authenticator = JoinTicketAuthenticator.Create(
            key,
            ValidationOptions(Audience));
        using JoinTicketIssuer issuer = JoinTicketIssuer.Create(key, Audience);
        Guid subject = Guid.NewGuid();
        byte[] claims = [0x10, 0x20, 0x30, 0x40];
        using IssuedJoinTicket ticket = issuer.Issue(
            subject,
            TimeSpan.FromSeconds(30),
            claims);
        using NetworkCredentials credentials = ticket.CreateCredentials();
        using QuicLocalDevelopmentIdentity identity = QuicLocalDevelopmentIdentity.Generate();
        var failures = new ConcurrentQueue<Exception>();
        using var ready = new ManualResetEventSlim();
        using var firstAccepted = new ManualResetEventSlim();
        using var restartRequested = new ManualResetEventSlim();
        using var restarted = new ManualResetEventSlim();
        using var stopRequested = new ManualResetEventSlim();
        JoinTicketIdentity? acceptedIdentity = null;
        ClientId acceptedClient = ClientId.None;
        bool identityClearedOnStop = false;

        var serverThread = new Thread(() =>
        {
            try
            {
                using NetSession server = NetSession.CreateStandalone();
                server.ClientConnected += client =>
                {
                    if (!server.TryGetAuthenticatedIdentity(client, out acceptedIdentity))
                        throw new InvalidOperationException("Connected client has no authenticated principal.");
                    acceptedClient = client;
                    firstAccepted.Set();
                };
                NetworkServerOptions options = NetworkServerOptions.Quic(
                    (ushort)port,
                    identity.ServerIdentity,
                    authenticator,
                    "127.0.0.1");
                server.StartServer(options);
                ready.Set();
                while (!restartRequested.IsSet)
                {
                    server.Tick();
                    Thread.Sleep(2);
                }
                server.Stop();
                identityClearedOnStop = !server.TryGetAuthenticatedIdentity(
                    acceptedClient,
                    out _);
                server.StartServer(options);
                restarted.Set();
                while (!stopRequested.IsSet)
                {
                    server.Tick();
                    Thread.Sleep(2);
                }
            }
            catch (Exception exception)
            {
                failures.Enqueue(exception);
                ready.Set();
                restarted.Set();
            }
        });

        serverThread.Start();
        try
        {
            Assert.True(ready.Wait(TimeSpan.FromSeconds(10)));
            ThrowThreadFailure(failures);

            QuicClientOutcome first = RunQuicClient(
                port,
                identity.ClientTrust,
                credentials,
                failures);
            Assert.True(first.Connected);
            Assert.False(first.Errored);
            Assert.True(firstAccepted.Wait(TimeSpan.FromSeconds(10)));
            JoinTicketIdentity principal = Assert.IsType<JoinTicketIdentity>(acceptedIdentity);
            Assert.Equal(subject, principal.Subject);
            Assert.Equal(claims, principal.Claims.ToArray());
            Assert.Equal(ticket.ExpiresAt, principal.ExpiresAt);

            restartRequested.Set();
            Assert.True(restarted.Wait(TimeSpan.FromSeconds(10)));
            ThrowThreadFailure(failures);
            Assert.True(identityClearedOnStop);

            QuicClientOutcome replay = RunQuicClient(
                port,
                identity.ClientTrust,
                credentials,
                failures);
            Assert.False(replay.Connected);
            Assert.True(replay.Errored);
            ThrowThreadFailure(failures);
        }
        finally
        {
            stopRequested.Set();
            restartRequested.Set();
            Assert.True(serverThread.Join(TimeSpan.FromSeconds(10)));
            CryptographicOperations.ZeroMemory(secret);
        }
    }

    private static JoinTicketValidationOptions ValidationOptions(string audience) => new()
    {
        Audience = audience,
        ClockSkew = TimeSpan.Zero,
        MaxLifetime = TimeSpan.FromMinutes(5),
        ReplayCapacity = 16,
    };

    private static int PickFreePort()
    {
        var listener = new System.Net.Sockets.TcpListener(
            System.Net.IPAddress.Loopback,
            0);
        listener.Start();
        int port = ((System.Net.IPEndPoint)listener.LocalEndpoint).Port;
        listener.Stop();
        return port;
    }

    private static int PickFreeUdpPort()
    {
        using var socket = new System.Net.Sockets.UdpClient(0);
        return ((System.Net.IPEndPoint)socket.Client.LocalEndPoint!).Port;
    }

    private static QuicClientOutcome RunQuicClient(
        int port,
        QuicClientTrust trust,
        NetworkCredentials credentials,
        ConcurrentQueue<Exception> failures)
    {
        bool connected = false;
        bool errored = false;
        var thread = new Thread(() =>
        {
            try
            {
                using NetSession client = NetSession.CreateStandalone();
                client.ClientConnected += _ => connected = true;
                client.ConnectionError += (_, _) => errored = true;
                client.ClientDisconnected += (_, reason) =>
                    errored |= reason == DisconnectReason.AuthRejected;
                client.StartClient(NetworkClientOptions.Quic(
                    NetworkEndpoint.Quic("127.0.0.1", (ushort)port),
                    trust,
                    credentials));
                DateTime deadline = DateTime.UtcNow.AddSeconds(10);
                while (!connected && !errored && DateTime.UtcNow < deadline)
                {
                    client.Tick();
                    Thread.Sleep(2);
                }
            }
            catch (Exception exception)
            {
                failures.Enqueue(exception);
            }
        });
        thread.Start();
        Assert.True(thread.Join(TimeSpan.FromSeconds(12)));
        ThrowThreadFailure(failures);
        return new QuicClientOutcome(connected, errored);
    }

    private static void ThrowThreadFailure(ConcurrentQueue<Exception> failures)
    {
        if (failures.TryDequeue(out Exception? failure))
            throw new AggregateException("Native QUIC worker failed.", failure);
    }

    private readonly record struct QuicClientOutcome(bool Connected, bool Errored);

    private sealed class RecordingNativeLifecycle : INativeNetBackendLifecycle
    {
        internal Exception? StopFailure { get; set; }
        internal Exception? RevokeFailure { get; set; }
        internal int StopCalls { get; private set; }
        internal int RevokeCalls { get; private set; }
        internal ulong LastRevokedLease { get; private set; }

        public void Stop()
        {
            StopCalls++;
            if (StopFailure is not null)
                throw StopFailure;
        }

        public void RevokeValidator(ulong validatorLease)
        {
            RevokeCalls++;
            LastRevokedLease = validatorLease;
            if (RevokeFailure is not null)
                throw RevokeFailure;
        }
    }

    private sealed class MutableTimeProvider : TimeProvider
    {
        private DateTimeOffset _utcNow;

        public MutableTimeProvider(DateTimeOffset utcNow)
        {
            _utcNow = utcNow;
        }

        public override DateTimeOffset GetUtcNow() => _utcNow;

        public void Advance(TimeSpan duration)
        {
            _utcNow = _utcNow.Add(duration);
        }
    }
}
