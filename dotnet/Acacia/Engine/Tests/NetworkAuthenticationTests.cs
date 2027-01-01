using System.Collections.Concurrent;
using System.Security.Cryptography;
using Acacia.Engine.Networking;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class NetworkAuthenticationTests
{
    private const string Audience = "server-alpha";

    [Fact]
    public void JoinTicket_RoundTripsSubjectClaimsAndBase64Url()
    {
        var time = new MutableTimeProvider(DateTimeOffset.FromUnixTimeSeconds(1_700_000_000));
        byte[] secret = Enumerable
            .Range(0, JoinTicketSigningKey.SecretSize)
            .Select(static value => (byte)value)
            .ToArray();
        using JoinTicketSigningKey key = JoinTicketSigningKey.FromBytes(0x01020304, secret);
        using JoinTicketIssuer issuer = new JoinTicketIssuer(key, Audience, time);
        using JoinTicketAuthenticator authenticator = new JoinTicketAuthenticator(
            key,
            ValidationOptions(Audience),
            time
        );
        Guid subject = Guid.Parse("00112233-4455-6677-8899-aabbccddeeff");
        using IssuedJoinTicket ticket = issuer.Issue(subject, TimeSpan.FromSeconds(30), new byte[] { 1, 2, 3, 4 });
        using NetworkCredentials credentials = NetworkCredentials.JoinTicket(ticket.ExportBase64Url());
        byte[] snapshot = credentials.CreateSnapshot();

        Assert.True(authenticator.TryValidate(snapshot, out JoinTicketIdentity? identity));
        Assert.NotNull(identity);
        Assert.Equal(subject, identity.Subject);
        Assert.Equal(new byte[] { 1, 2, 3, 4 }, identity.Claims.ToArray());
        Assert.Equal(time.GetUtcNow(), identity.IssuedAt);
        Assert.Equal(time.GetUtcNow().AddSeconds(30), identity.ExpiresAt);

        CryptographicOperations.ZeroMemory(snapshot);
        CryptographicOperations.ZeroMemory(secret);
    }

    [Fact]
    public void JoinTicket_AudienceIsCanonicalAcrossIssuerAndAuthenticator()
    {
        byte[] secret = Enumerable.Repeat((byte)0x2A, JoinTicketSigningKey.SecretSize).ToArray();
        using JoinTicketSigningKey key = JoinTicketSigningKey.FromBytes(1, secret);
        using JoinTicketIssuer issuer = new JoinTicketIssuer(key, $"  {Audience}  ");
        using JoinTicketAuthenticator authenticator = new JoinTicketAuthenticator(
            key,
            ValidationOptions($"  {Audience}  ")
        );
        using IssuedJoinTicket ticket = issuer.Issue(Guid.NewGuid(), TimeSpan.FromSeconds(30));
        byte[] snapshot = ticket.CreateSnapshot();

        Assert.Equal(Audience, ticket.Audience);
        Assert.Equal(Audience, authenticator.Audience);
        Assert.True(authenticator.TryValidate(snapshot, out _));

        CryptographicOperations.ZeroMemory(snapshot);
        CryptographicOperations.ZeroMemory(secret);
    }

    [Fact]
    public void JoinTicket_MutationWrongAudienceExpiryFutureAndReplayFailClosed()
    {
        var time = new MutableTimeProvider(DateTimeOffset.FromUnixTimeSeconds(1_700_000_000));
        byte[] secret = Enumerable.Repeat((byte)0x5A, JoinTicketSigningKey.SecretSize).ToArray();
        using JoinTicketSigningKey key = JoinTicketSigningKey.FromBytes(9, secret);
        using JoinTicketIssuer issuer = new JoinTicketIssuer(key, Audience, time);
        using IssuedJoinTicket issued = issuer.Issue(Guid.NewGuid(), TimeSpan.FromSeconds(10));
        byte[] ticket = issued.CreateSnapshot();

        using (
            JoinTicketAuthenticator wrongAudience = new JoinTicketAuthenticator(
                key,
                ValidationOptions("another-server"),
                time
            )
        )
        {
            Assert.False(wrongAudience.TryValidate(ticket, out _));
        }

        byte[] mutated = ticket.ToArray();
        mutated[^1] ^= 0x80;
        using (
            JoinTicketAuthenticator mutationVerifier = new JoinTicketAuthenticator(
                key,
                ValidationOptions(Audience),
                time
            )
        )
        {
            Assert.False(mutationVerifier.TryValidate(mutated, out _));
        }

        using (
            JoinTicketAuthenticator replayVerifier = new JoinTicketAuthenticator(key, ValidationOptions(Audience), time)
        )
        {
            Assert.True(replayVerifier.TryValidate(ticket, out _));
            Assert.False(replayVerifier.TryValidate(ticket, out _));
        }

        time.Advance(TimeSpan.FromSeconds(11));
        using (
            JoinTicketAuthenticator expiredVerifier = new JoinTicketAuthenticator(
                key,
                ValidationOptions(Audience),
                time
            )
        )
        {
            Assert.False(expiredVerifier.TryValidate(ticket, out _));
        }

        var futureIssuerTime = new MutableTimeProvider(time.GetUtcNow().AddMinutes(1));
        using JoinTicketIssuer futureIssuer = new JoinTicketIssuer(key, Audience, futureIssuerTime);
        using IssuedJoinTicket futureIssued = futureIssuer.Issue(Guid.NewGuid(), TimeSpan.FromSeconds(10));
        byte[] futureTicket = futureIssued.CreateSnapshot();
        using (
            JoinTicketAuthenticator futureVerifier = new JoinTicketAuthenticator(key, ValidationOptions(Audience), time)
        )
        {
            Assert.False(futureVerifier.TryValidate(futureTicket, out _));
        }

        CryptographicOperations.ZeroMemory(secret);
        CryptographicOperations.ZeroMemory(ticket);
        CryptographicOperations.ZeroMemory(mutated);
        CryptographicOperations.ZeroMemory(futureTicket);
    }

    [Fact]
    public void JoinTicket_ReplayCacheIsBoundedAndPrunesExpiredEntries()
    {
        var time = new MutableTimeProvider(DateTimeOffset.FromUnixTimeSeconds(1_700_000_000));
        byte[] secret = Enumerable.Repeat((byte)0x77, JoinTicketSigningKey.SecretSize).ToArray();
        using JoinTicketSigningKey key = JoinTicketSigningKey.FromBytes(3, secret);
        using JoinTicketIssuer issuer = new JoinTicketIssuer(key, Audience, time);
        using JoinTicketAuthenticator authenticator = new JoinTicketAuthenticator(
            key,
            new JoinTicketValidationOptions
            {
                Audience = Audience,
                ClockSkew = TimeSpan.Zero,
                MaxLifetime = TimeSpan.FromMinutes(5),
                ReplayCapacity = 1,
            },
            time
        );
        using IssuedJoinTicket first = issuer.Issue(Guid.NewGuid(), TimeSpan.FromSeconds(10));
        using IssuedJoinTicket second = issuer.Issue(Guid.NewGuid(), TimeSpan.FromSeconds(10));
        byte[] firstBytes = first.CreateSnapshot();
        byte[] secondBytes = second.CreateSnapshot();

        Assert.True(authenticator.TryValidate(firstBytes, out _));
        Assert.False(authenticator.TryValidate(secondBytes, out _));

        time.Advance(TimeSpan.FromSeconds(11));
        using IssuedJoinTicket third = issuer.Issue(Guid.NewGuid(), TimeSpan.FromSeconds(10));
        byte[] thirdBytes = third.CreateSnapshot();
        Assert.True(authenticator.TryValidate(thirdBytes, out _));

        CryptographicOperations.ZeroMemory(secret);
        CryptographicOperations.ZeroMemory(firstBytes);
        CryptographicOperations.ZeroMemory(secondBytes);
        CryptographicOperations.ZeroMemory(thirdBytes);
    }

    [Fact]
    public void JoinTicket_ReplayCachePreservesDeterministicExpirationBoundaries()
    {
        var cache = new JoinTicketReplayCache(3);
        var first = new JoinTicketNonce(1, 1);
        var earliest = new JoinTicketNonce(1, 2);
        var middle = new JoinTicketNonce(1, 3);
        var replacement = new JoinTicketNonce(1, 4);

        Assert.True(cache.TrySpend(first, expiresAt: 30, oldestAcceptedExpiration: 0));
        Assert.True(cache.TrySpend(earliest, expiresAt: 10, oldestAcceptedExpiration: 0));
        Assert.True(cache.TrySpend(middle, expiresAt: 20, oldestAcceptedExpiration: 0));
        Assert.False(cache.TrySpend(replacement, expiresAt: 40, oldestAcceptedExpiration: 10));
        Assert.True(cache.TrySpend(replacement, expiresAt: 40, oldestAcceptedExpiration: 11));
        Assert.Equal(3, cache.Count);

        Assert.True(cache.TrySpend(first, expiresAt: 50, oldestAcceptedExpiration: 31));
        Assert.False(cache.TrySpend(first, expiresAt: 60, oldestAcceptedExpiration: 31));
        Assert.True(cache.TrySpend(new JoinTicketNonce(1, 5), expiresAt: 60, oldestAcceptedExpiration: 21));
        Assert.False(cache.TrySpend(new JoinTicketNonce(1, 6), expiresAt: 70, oldestAcceptedExpiration: 40));
        Assert.True(cache.TrySpend(new JoinTicketNonce(1, 6), expiresAt: 70, oldestAcceptedExpiration: 41));
        Assert.Equal(3, cache.Count);

        cache.Clear();
        Assert.Equal(0, cache.Count);
        Assert.True(cache.TrySpend(first, expiresAt: 80, oldestAcceptedExpiration: 0));
    }

    [Fact]
    public void JoinTicket_ReplayCacheMaximumCapacityAdmissionsRemainCorrect()
    {
        int capacity = JoinTicketWire.MaxReplayCapacity;
        var cache = new JoinTicketReplayCache(capacity);
        Assert.True(cache.TrySpend(new JoinTicketNonce(0, 1), expiresAt: 100, oldestAcceptedExpiration: 0));

        bool allAccepted = true;
        for (int index = 1; index < capacity; index++)
        {
            allAccepted &= cache.TrySpend(
                new JoinTicketNonce(0, checked((ulong)index + 1)),
                expiresAt: 100,
                oldestAcceptedExpiration: 0
            );
        }
        Assert.True(allAccepted);
        Assert.Equal(capacity, cache.Count);
        Assert.False(cache.TrySpend(new JoinTicketNonce(1, 1), expiresAt: 300, oldestAcceptedExpiration: 100));

        Assert.True(cache.TrySpend(new JoinTicketNonce(1, 1), expiresAt: 300, oldestAcceptedExpiration: 101));
        allAccepted = true;
        for (int index = 1; index < capacity; index++)
        {
            allAccepted &= cache.TrySpend(
                new JoinTicketNonce(1, checked((ulong)index + 1)),
                expiresAt: 300,
                oldestAcceptedExpiration: 101
            );
        }
        Assert.True(allAccepted);
        Assert.Equal(capacity, cache.Count);
        Assert.False(
            cache.TrySpend(
                new JoinTicketNonce(1, checked((ulong)capacity)),
                expiresAt: 400,
                oldestAcceptedExpiration: 101
            )
        );
        Assert.False(cache.TrySpend(new JoinTicketNonce(2, 1), expiresAt: 400, oldestAcceptedExpiration: 101));
    }

    private const long Tick = 1;
    private const long Second = TimeSpan.TicksPerSecond;
    private const long MaxSkew = 30 * Second;
    private const long MaxLifetime = 300 * Second;

    [Theory]
    [InlineData(0, true)]
    [InlineData(Tick, true)]
    [InlineData(MaxSkew - Tick, true)]
    [InlineData(MaxSkew, true)]
    [InlineData(MaxSkew + Tick, false)]
    [InlineData(-Tick, false)]
    public void JoinTicket_ClockSkewBoundsMatchRust(long ticks, bool accepted)
    {
        AssertOptionsBound(
            new JoinTicketValidationOptions { Audience = Audience, ClockSkew = new TimeSpan(ticks) },
            accepted
        );
    }

    [Theory]
    [InlineData(0, false)]
    [InlineData(-Tick, false)]
    [InlineData(Tick, true)]
    [InlineData(MaxLifetime - Tick, true)]
    [InlineData(MaxLifetime, true)]
    [InlineData(MaxLifetime + Tick, false)]
    public void JoinTicket_MaxLifetimeBoundsMatchRust(long ticks, bool accepted)
    {
        AssertOptionsBound(
            new JoinTicketValidationOptions { Audience = Audience, MaxLifetime = new TimeSpan(ticks) },
            accepted
        );
    }

    [Fact]
    public void JoinTicket_FractionalMaxLifetimeRoundsUpToWholeSeconds()
    {
        var time = new MutableTimeProvider(DateTimeOffset.FromUnixTimeSeconds(1_700_000_000));
        byte[] secret = Enumerable.Repeat((byte)0x31, JoinTicketSigningKey.SecretSize).ToArray();
        using JoinTicketSigningKey key = JoinTicketSigningKey.FromBytes(5, secret);
        using JoinTicketIssuer issuer = new JoinTicketIssuer(key, Audience, time);
        using JoinTicketAuthenticator fractional = new JoinTicketAuthenticator(
            key,
            new JoinTicketValidationOptions { Audience = Audience, MaxLifetime = TimeSpan.FromMilliseconds(1500) },
            time
        );
        using JoinTicketAuthenticator oneTick = new JoinTicketAuthenticator(
            key,
            new JoinTicketValidationOptions { Audience = Audience, MaxLifetime = new TimeSpan(Tick) },
            time
        );
        Assert.True(TryValidate(fractional, issuer, TimeSpan.FromSeconds(2)));
        Assert.False(TryValidate(fractional, issuer, TimeSpan.FromSeconds(3)));
        Assert.True(TryValidate(oneTick, issuer, TimeSpan.FromSeconds(1)));
        Assert.False(TryValidate(oneTick, issuer, TimeSpan.FromSeconds(2)));

        CryptographicOperations.ZeroMemory(secret);
    }

    [Fact]
    public void JoinTicket_FractionalClockSkewRoundsUpToWholeSeconds()
    {
        var now = DateTimeOffset.FromUnixTimeSeconds(1_700_000_000);
        var verifierTime = new MutableTimeProvider(now);
        byte[] secret = Enumerable.Repeat((byte)0x32, JoinTicketSigningKey.SecretSize).ToArray();
        using JoinTicketSigningKey key = JoinTicketSigningKey.FromBytes(6, secret);
        using JoinTicketAuthenticator authenticator = new JoinTicketAuthenticator(
            key,
            new JoinTicketValidationOptions
            {
                Audience = Audience,
                ClockSkew = TimeSpan.FromMilliseconds(500),
                MaxLifetime = TimeSpan.FromMinutes(1),
            },
            verifierTime
        );

        Assert.True(TryValidateIssuedAt(authenticator, key, now.AddSeconds(1), TimeSpan.FromSeconds(30)));
        Assert.False(TryValidateIssuedAt(authenticator, key, now.AddSeconds(2), TimeSpan.FromSeconds(30)));
        Assert.True(TryValidateIssuedAt(authenticator, key, now.AddSeconds(-31), TimeSpan.FromSeconds(30)));
        Assert.False(TryValidateIssuedAt(authenticator, key, now.AddSeconds(-32), TimeSpan.FromSeconds(30)));

        CryptographicOperations.ZeroMemory(secret);
    }

    private static void AssertOptionsBound(JoinTicketValidationOptions options, bool accepted)
    {
        byte[] secret = Enumerable.Repeat((byte)0x33, JoinTicketSigningKey.SecretSize).ToArray();
        using JoinTicketSigningKey key = JoinTicketSigningKey.FromBytes(7, secret);
        if (accepted)
        {
            using JoinTicketAuthenticator authenticator = new JoinTicketAuthenticator(key, options);
        }
        else
        {
            Assert.Throws<ArgumentOutOfRangeException>(() => new JoinTicketAuthenticator(key, options));
        }
        CryptographicOperations.ZeroMemory(secret);
    }

    private static bool TryValidate(JoinTicketAuthenticator authenticator, JoinTicketIssuer issuer, TimeSpan lifetime)
    {
        using IssuedJoinTicket ticket = issuer.Issue(Guid.NewGuid(), lifetime);
        byte[] snapshot = ticket.CreateSnapshot();
        bool accepted = authenticator.TryValidate(snapshot, out _);
        CryptographicOperations.ZeroMemory(snapshot);
        return accepted;
    }

    private static bool TryValidateIssuedAt(
        JoinTicketAuthenticator authenticator,
        JoinTicketSigningKey key,
        DateTimeOffset issuedAt,
        TimeSpan lifetime
    )
    {
        using JoinTicketIssuer issuer = new JoinTicketIssuer(key, Audience, new MutableTimeProvider(issuedAt));
        return TryValidate(authenticator, issuer, lifetime);
    }

    [Fact]
    public void JoinTicket_WireLayoutAndTagMatchRust()
    {
        byte[] key = Enumerable.Range(0, 32).Select(static value => (byte)value).ToArray();
        byte[] nonce = Enumerable.Range(0xA0, 16).Select(static value => (byte)value).ToArray();
        byte[] audience = RuntimeReferenceGuards.StrictUtf8.GetBytes(Audience);
        byte[] ticket = JoinTicketWire.Create(
            0x01020304,
            key,
            1_700_000_000,
            1_700_000_030,
            nonce,
            Guid.Parse("00112233-4455-6677-8899-aabbccddeeff"),
            audience,
            new byte[] { 1, 2, 3, 4 }
        );

        ReadOnlySpan<byte> body = ticket.AsSpan(0, ticket.Length - 32);
        Assert.Equal("41434A54", Convert.ToHexString(body[..4]));
        Assert.Equal(
            "01020304000000006553F100000000006553F11E"
                + "A0A1A2A3A4A5A6A7A8A9AAABACADAEAF"
                + "00112233445566778899AABBCCDDEEFF000C0004"
                + "7365727665722D616C70686101020304",
            Convert.ToHexString(body[5..])
        );
        Assert.Equal(HMACSHA256.HashData(key, body), ticket[^32..]);

        CryptographicOperations.ZeroMemory(key);
        CryptographicOperations.ZeroMemory(ticket);
    }

    [Fact]
    public void JoinTicket_SecretsAreRedactedAndDisposedInstancesFail()
    {
        byte[] secret = Enumerable.Repeat((byte)0xAB, JoinTicketSigningKey.SecretSize).ToArray();
        var key = JoinTicketSigningKey.FromBytes(12, secret);
        var issuer = new JoinTicketIssuer(key, Audience);
        IssuedJoinTicket ticket = issuer.Issue(Guid.NewGuid(), TimeSpan.FromSeconds(30));
        NetworkCredentials credentials = ticket.CreateCredentials();
        var authenticator = new JoinTicketAuthenticator(key, ValidationOptions(Audience));
        string secretHex = Convert.ToHexString(secret);

        Assert.DoesNotContain(secretHex, key.ToString(), StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain(secretHex, issuer.ToString(), StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain(secretHex, authenticator.ToString(), StringComparison.OrdinalIgnoreCase);
        Assert.Contains("redacted", credentials.ToString(), StringComparison.OrdinalIgnoreCase);

        credentials.Dispose();
        ticket.Dispose();
        authenticator.Dispose();
        issuer.Dispose();
        key.Dispose();

        Assert.Throws<ObjectDisposedException>(() => credentials.CreateSnapshot());
        Assert.Throws<ObjectDisposedException>(() => ticket.ExportBase64Url());
        Assert.Throws<ObjectDisposedException>(() => issuer.Issue(Guid.NewGuid(), TimeSpan.FromSeconds(1)));
        Assert.Throws<ObjectDisposedException>(() => authenticator.TryValidate(new byte[93], out _));
        Assert.Throws<ObjectDisposedException>(() => key.CreateSnapshot());
        CryptographicOperations.ZeroMemory(secret);
    }

    [Fact]
    public void NativeBackend_StopFailureStillRevokesValidatorAndRemainsRetryable()
    {
        var lifecycle = new RecordingNativeLifecycle();
        var backend = new NativeNetBackend(lifecycle);
        var primary = NetException.Transport("injected native stop failure");
        backend.AttachAuthorityLeaseForTesting(new object(), validatorLease: 41);
        lifecycle.StopFailure = primary;

        try
        {
            NetException failure = Assert.Throws<NetException>(() => backend.Stop());

            Assert.Same(primary, failure);
            Assert.Equal(1, lifecycle.StopCalls);
            Assert.Equal(1, lifecycle.RevokeCalls);
            Assert.Equal((ulong)41, lifecycle.LastRevokedLease);
            Assert.True(backend.IsActiveForTesting);
            Assert.False(backend.HasAuthenticatorHandleForTesting);

            lifecycle.StopFailure = null;
            backend.Stop();

            Assert.Equal(2, lifecycle.StopCalls);
            Assert.Equal(1, lifecycle.RevokeCalls);
            Assert.False(backend.IsActiveForTesting);
        }
        finally
        {
            lifecycle.StopFailure = null;
            lifecycle.RevokeFailure = null;
            backend.Dispose();
        }
    }

    [Fact]
    public void NativeBackend_RevokeFailureRetainsHandleAndRetrySkipsNativeStop()
    {
        var lifecycle = new RecordingNativeLifecycle();
        var backend = new NativeNetBackend(lifecycle);
        var failure = NetException.Transport("injected validator revoke failure");
        backend.AttachAuthorityLeaseForTesting(new object(), validatorLease: 59);
        lifecycle.RevokeFailure = failure;

        try
        {
            NetException thrown = Assert.Throws<NetException>(() => backend.Stop());

            Assert.Same(failure, thrown);
            Assert.Equal(1, lifecycle.StopCalls);
            Assert.Equal(1, lifecycle.RevokeCalls);
            Assert.Equal((ulong)59, lifecycle.LastRevokedLease);
            Assert.False(backend.IsActiveForTesting);
            Assert.True(backend.HasAuthenticatorHandleForTesting);

            lifecycle.RevokeFailure = null;
            backend.Stop();

            Assert.Equal(1, lifecycle.StopCalls);
            Assert.Equal(2, lifecycle.RevokeCalls);
            Assert.False(backend.IsActiveForTesting);
            Assert.False(backend.HasAuthenticatorHandleForTesting);
        }
        finally
        {
            lifecycle.StopFailure = null;
            lifecycle.RevokeFailure = null;
            backend.Dispose();
        }
    }

    [Fact]
    public void NativeBackend_RevokeFailureRetainsHandleWithoutMaskingStopFailure()
    {
        var lifecycle = new RecordingNativeLifecycle();
        var backend = new NativeNetBackend(lifecycle);
        var primary = NetException.Transport("injected native stop failure");
        var secondary = NetException.Transport("injected validator revoke failure");
        backend.AttachAuthorityLeaseForTesting(new object(), validatorLease: 73);
        lifecycle.StopFailure = primary;
        lifecycle.RevokeFailure = secondary;

        try
        {
            NetException failure = Assert.Throws<NetException>(() => backend.Stop());

            Assert.Same(primary, failure);
            Assert.Equal(1, lifecycle.StopCalls);
            Assert.Equal(1, lifecycle.RevokeCalls);
            Assert.True(backend.IsActiveForTesting);
            Assert.True(backend.HasAuthenticatorHandleForTesting);

            lifecycle.StopFailure = null;
            lifecycle.RevokeFailure = null;
            backend.Stop();

            Assert.Equal(2, lifecycle.StopCalls);
            Assert.Equal(2, lifecycle.RevokeCalls);
            Assert.False(backend.IsActiveForTesting);
            Assert.False(backend.HasAuthenticatorHandleForTesting);
        }
        finally
        {
            lifecycle.StopFailure = null;
            lifecycle.RevokeFailure = null;
            backend.Dispose();
        }
    }

    [Fact]
    public void NativeBackend_DisposeRevokesValidatorAfterStopFailure()
    {
        var lifecycle = new RecordingNativeLifecycle
        {
            StopFailure = NetException.Transport("injected native stop failure"),
        };
        var backend = new NativeNetBackend(lifecycle);
        backend.AttachAuthorityLeaseForTesting(new object(), validatorLease: 97);

        try
        {
            backend.Dispose();

            Assert.Equal(1, lifecycle.StopCalls);
            Assert.Equal(1, lifecycle.RevokeCalls);
            Assert.True(backend.IsActiveForTesting);
            Assert.False(backend.HasAuthenticatorHandleForTesting);

            lifecycle.StopFailure = null;
            backend.Dispose();

            Assert.Equal(2, lifecycle.StopCalls);
            Assert.Equal(1, lifecycle.RevokeCalls);
            Assert.False(backend.IsActiveForTesting);
        }
        finally
        {
            lifecycle.StopFailure = null;
            lifecycle.RevokeFailure = null;
            backend.Dispose();
        }
    }

    [Fact]
    public async Task WebSocket_ConnectedIsPublishedOnlyAfterAuthenticationAndIdentity()
    {
        int port = PickFreePort();
        byte[] secret = Enumerable.Repeat((byte)0x31, JoinTicketSigningKey.SecretSize).ToArray();
        using JoinTicketSigningKey key = JoinTicketSigningKey.FromBytes(1, secret);
        using JoinTicketIssuer issuer = new JoinTicketIssuer(key, Audience);
        using JoinTicketAuthenticator authenticator = new JoinTicketAuthenticator(key, ValidationOptions(Audience));
        using IssuedJoinTicket ticket = issuer.Issue(Guid.NewGuid(), TimeSpan.FromSeconds(30));
        using NetworkCredentials credentials = ticket.CreateCredentials();
        using var server = new NativeNetworkHarness();
        using NetSession client = NetSession.Create();
        ConnectionId identityInsideCallback = ConnectionId.None;
        client.ClientConnected += _ => identityInsideCallback = client.LocalClientId;

        server.StartServer(
            new NetworkServerOptions(
                [NetworkListener.WebSocket("127.0.0.1", (ushort)port, "/", WebSocketServerSecurity.LocalDevelopment())],
                authenticator
            )
        );
        client.StartClient(
            NetworkClientOptions.WebSocket(
                NetworkEndpoint.WebSocket("127.0.0.1", (ushort)port),
                credentials,
                NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment
            )
        );

        for (int i = 0; i < 300 && !identityInsideCallback.IsValid; i++)
        {
            server.Tick();
            client.Tick();
            await Task.Delay(5, TestContext.Current.CancellationToken);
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
        using JoinTicketAuthenticator authenticator = new JoinTicketAuthenticator(
            serverKey,
            ValidationOptions(Audience)
        );
        using JoinTicketIssuer wrongIssuer = new JoinTicketIssuer(wrongKey, Audience);
        using IssuedJoinTicket wrongTicket = wrongIssuer.Issue(Guid.NewGuid(), TimeSpan.FromSeconds(30));
        using NetworkCredentials wrongCredentials = wrongTicket.CreateCredentials();
        using var server = new NativeNetworkHarness();
        using NetSession rejectedClient = NetSession.Create();
        DisconnectReason? rejectedReason = null;
        rejectedClient.ClientDisconnected += (_, reason) => rejectedReason = reason;

        server.StartServer(
            new NetworkServerOptions(
                [NetworkListener.WebSocket("127.0.0.1", (ushort)port, "/", WebSocketServerSecurity.LocalDevelopment())],
                authenticator
            )
        );
        rejectedClient.StartClient(
            NetworkClientOptions.WebSocket(
                NetworkEndpoint.WebSocket("127.0.0.1", (ushort)port),
                wrongCredentials,
                NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment
            )
        );
        for (int i = 0; i < 300 && rejectedReason is null; i++)
        {
            server.Tick();
            rejectedClient.Tick();
            await Task.Delay(5, TestContext.Current.CancellationToken);
        }

        Assert.IsType<DisconnectReason.AuthRejected>(rejectedReason);
        Assert.Empty(rejectedClient.Connections);
        Assert.Empty(server.Connections);

        using JoinTicketIssuer validIssuer = new JoinTicketIssuer(serverKey, Audience);
        using IssuedJoinTicket validTicket = validIssuer.Issue(Guid.NewGuid(), TimeSpan.FromSeconds(30));
        using NetworkCredentials replayedCredentials = validTicket.CreateCredentials();
        using (var firstClient = NetSession.Create())
        {
            firstClient.StartClient(
                NetworkClientOptions.WebSocket(
                    NetworkEndpoint.WebSocket("127.0.0.1", (ushort)port),
                    replayedCredentials,
                    NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment
                )
            );
            for (int i = 0; i < 300 && firstClient.Connections.Count == 0; i++)
            {
                server.Tick();
                firstClient.Tick();
                await Task.Delay(5, TestContext.Current.CancellationToken);
            }
            Assert.Single(firstClient.Connections);
            firstClient.Stop();
        }
        for (int i = 0; i < 100 && server.Connections.Count != 0; i++)
        {
            server.Tick();
            await Task.Delay(5, TestContext.Current.CancellationToken);
        }

        using var replayClient = NetSession.Create();
        DisconnectReason? replayReason = null;
        replayClient.ClientDisconnected += (_, reason) => replayReason = reason;
        replayClient.StartClient(
            NetworkClientOptions.WebSocket(
                NetworkEndpoint.WebSocket("127.0.0.1", (ushort)port),
                replayedCredentials,
                NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment
            )
        );
        for (int i = 0; i < 300 && replayReason is null; i++)
        {
            server.Tick();
            replayClient.Tick();
            await Task.Delay(5, TestContext.Current.CancellationToken);
        }

        Assert.IsType<DisconnectReason.AuthRejected>(replayReason);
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
        using JoinTicketAuthenticator authenticator = new JoinTicketAuthenticator(key, ValidationOptions(Audience));
        using JoinTicketIssuer issuer = new JoinTicketIssuer(key, Audience);
        Guid subject = Guid.NewGuid();
        byte[] claims = [0x10, 0x20, 0x30, 0x40];
        using IssuedJoinTicket ticket = issuer.Issue(subject, TimeSpan.FromSeconds(30), claims);
        using NetworkCredentials credentials = ticket.CreateCredentials();
        NetworkServerOptions server = new NetworkServerOptions(
            [NetworkListener.WebSocket("127.0.0.1", (ushort)port, "/", WebSocketServerSecurity.LocalDevelopment())],
            authenticator
        );
        NetworkClientOptions localClient = NetworkClientOptions.WebSocket(
            NetworkEndpoint.WebSocket("127.0.0.1", (ushort)port),
            credentials
        );
        NetworkClientOptions remoteClient = NetworkClientOptions.WebSocket(
            NetworkEndpoint.WebSocket("game.example", (ushort)port),
            credentials
        );

        Assert.Equal(0u, server.Listeners[0].WebSocketSecurity!.Mode);
        Assert.Equal(
            NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment,
            localClient.CredentialTransportPolicy
        );
        Assert.Equal(NetworkCredentialTransportPolicy.RequireEncryption, remoteClient.CredentialTransportPolicy);
        using NetSession remoteSession = NetSession.Create();
        Assert.Throws<ArgumentException>(() =>
            remoteSession.StartClient(
                NetworkClientOptions.WebSocket(
                    NetworkEndpoint.WebSocket("game.example", (ushort)port),
                    credentials,
                    NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment
                )
            )
        );
        CryptographicOperations.ZeroMemory(secret);
    }

    [Fact]
    public void Quic_ManagedAuthenticatorRejectsReplayAfterNativeRestart()
    {
        int port = PickFreeUdpPort();
        byte[] secret = Enumerable.Repeat((byte)0x71, JoinTicketSigningKey.SecretSize).ToArray();
        using JoinTicketSigningKey key = JoinTicketSigningKey.FromBytes(1, secret);
        using JoinTicketAuthenticator authenticator = new JoinTicketAuthenticator(key, ValidationOptions(Audience));
        using JoinTicketIssuer issuer = new JoinTicketIssuer(key, Audience);
        Guid subject = Guid.NewGuid();
        byte[] claims = [0x10, 0x20, 0x30, 0x40];
        using IssuedJoinTicket ticket = issuer.Issue(subject, TimeSpan.FromSeconds(30), claims);
        using NetworkCredentials credentials = ticket.CreateCredentials();
        using QuicLocalDevelopmentIdentity identity = QuicLocalDevelopmentIdentity.Generate();
        var failures = new ConcurrentQueue<Exception>();
        using var ready = new ManualResetEventSlim();
        using var firstAccepted = new ManualResetEventSlim();
        using var restartRequested = new ManualResetEventSlim();
        using var restarted = new ManualResetEventSlim();
        using var stopRequested = new ManualResetEventSlim();
        JoinTicketIdentity? acceptedIdentity = null;
        ConnectionId acceptedClient = ConnectionId.None;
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
                NetworkServerOptions options = new NetworkServerOptions(
                    [NetworkListener.Quic("127.0.0.1", (ushort)port, identity.ServerIdentity)],
                    authenticator
                );
                server.StartServer(options);
                ready.Set();
                while (!restartRequested.IsSet)
                {
                    server.Tick();
                    Thread.Sleep(2);
                }
                server.Stop();
                identityClearedOnStop = !server.TryGetAuthenticatedIdentity(acceptedClient, out _);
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
            Assert.True(ready.Wait(TimeSpan.FromSeconds(10), TestContext.Current.CancellationToken));
            ThrowThreadFailure(failures);

            QuicClientOutcome first = RunQuicClient(port, identity.ClientTrust, credentials, failures);
            Assert.True(first.Connected);
            Assert.False(first.Errored);
            Assert.True(firstAccepted.Wait(TimeSpan.FromSeconds(10), TestContext.Current.CancellationToken));
            JoinTicketIdentity principal = Assert.IsType<JoinTicketIdentity>(acceptedIdentity);
            Assert.Equal(subject, principal.Subject);
            Assert.Equal(claims, principal.Claims.ToArray());
            Assert.Equal(ticket.ExpiresAt, principal.ExpiresAt);

            restartRequested.Set();
            Assert.True(restarted.Wait(TimeSpan.FromSeconds(10), TestContext.Current.CancellationToken));
            ThrowThreadFailure(failures);
            Assert.True(identityClearedOnStop);

            QuicClientOutcome replay = RunQuicClient(port, identity.ClientTrust, credentials, failures);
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

    private static JoinTicketValidationOptions ValidationOptions(string audience) =>
        new()
        {
            Audience = audience,
            ClockSkew = TimeSpan.Zero,
            MaxLifetime = TimeSpan.FromMinutes(5),
            ReplayCapacity = 16,
        };

    private static int PickFreePort()
    {
        var listener = new System.Net.Sockets.TcpListener(System.Net.IPAddress.Loopback, 0);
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
        ConcurrentQueue<Exception> failures
    )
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
                client.ClientDisconnected += (_, reason) => errored |= reason is DisconnectReason.AuthRejected;
                client.StartClient(
                    NetworkClientOptions.Quic(NetworkEndpoint.Quic("127.0.0.1", (ushort)port), trust, credentials)
                );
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
