using System.Collections.Concurrent;
using System.Security.Cryptography;
using Acacia.Engine.Networking;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>Sessions configured from launch values, with the cases of the Rust <c>net_core::launch</c> tests.</summary>
public sealed class NetworkLaunchTests : IDisposable
{
    private const string Audience = "launch-values";
    private const string Secret = "s3cret";
    private const string QuicListener = "quic://127.0.0.1:0";
    private const string WebSocketListener = "ws://127.0.0.1:0";

    private readonly JoinTicketSigningKey _key = JoinTicketSigningKey.FromBytes(
        1,
        Enumerable.Repeat((byte)7, 32).ToArray()
    );
    private readonly JoinTicketIssuer _issuer;
    private readonly JoinTicketAuthenticator _authenticator;
    private readonly List<NetworkCredentials> _credentials = [];
    private readonly DirectoryInfo _files = Directory.CreateTempSubdirectory("acacia-network-launch-");

    public NetworkLaunchTests()
    {
        _issuer = JoinTicketIssuer.Create(_key, Audience);
        _authenticator = JoinTicketAuthenticator.Create(_key, new JoinTicketValidationOptions { Audience = Audience });
        _ = global::Acacia.Engine.Generated.NetworkRegistration.Messages;
    }

    public void Dispose()
    {
        _files.Delete(recursive: true);
        foreach (NetworkCredentials credentials in _credentials)
            credentials.Dispose();
        _authenticator.Dispose();
        _issuer.Dispose();
        _key.Dispose();
    }

    [Fact]
    public void Options_NeedTheirKeyAndTheirArgument()
    {
        Assert.Throws<ArgumentNullException>(() => NetworkServerOptions.FromLaunch(null!));
        Assert.Throws<ArgumentNullException>(() => NetworkClientOptions.FromLaunch(null!));
        AssertServerRefused("launch key `net.listen` is not set: it needs 1 to 8 endpoints");
        AssertClientRefused("launch key `net.connect` is not set: it needs one `quic://<host>:<port>`");
    }

    [Theory]
    [InlineData(1)]
    [InlineData(8)]
    public void Listen_TakesOneToEightEndpoints(int count)
    {
        NetworkServerOptions? options = Server(
            ("net.listen", string.Join(",", Enumerable.Repeat(QuicListener, count)))
        );

        if (options is not null)
            Assert.Equal(count, options.Listeners.Count);
    }

    [Fact]
    public void Listen_ReadsEachEndpointInOrder()
    {
        NetworkServerOptions? options = Server(("net.listen", "quic://[::1]:7777, ws://127.0.0.1:0/game,ws://[::]:80"));
        if (options is null)
            return;

        Assert.Same(_authenticator, options.Authenticator);
        Assert.Equal(
            [
                (NetworkTransportKind.Quic, "::1", (ushort)7777, ""),
                (NetworkTransportKind.WebSocket, "127.0.0.1", (ushort)0, "/game"),
                (NetworkTransportKind.WebSocket, "::", (ushort)80, "/"),
            ],
            options.Listeners.Select(listener => (listener.Transport, listener.Host, listener.Port, listener.Path))
        );
        Assert.Null(options.Listeners[0].Identity);
        Assert.Equal(0u, options.Listeners[1].WebSocketSecurity!.Mode);
        Assert.Empty(options.Listeners[1].AllowedOrigins);
    }

    [Theory]
    [InlineData("")]
    [InlineData(Secret)]
    [InlineData("http://s3cret:1")]
    [InlineData("quic://s3cret:1")]
    [InlineData("ws://s3cret:1/")]
    [InlineData("quic://127.0.0.1:0,s3cret")]
    [InlineData("quic://127.0.0.1:0,")]
    [InlineData("ws://127.0.0.1:0/?s3cret")]
    public void Listen_RefusesAnyOtherText(string text) =>
        AssertServerRefused("launch key `net.listen` needs 1 to 8 endpoints", ("net.listen", text));

    [Fact]
    public void Listen_RefusesNineEndpoints() =>
        AssertServerRefused(
            "launch key `net.listen` needs 1 to 8 endpoints",
            ("net.listen", string.Join(",", Enumerable.Repeat(QuicListener, 9)))
        );

    [Theory]
    [InlineData("wss://127.0.0.1:0")]
    [InlineData("wss://s3cret:443/")]
    public void Listen_RefusesASecureEndpointAndSaysWhatToDo(string text) =>
        AssertServerRefused(
            "launch key `net.listen` takes no `wss://` endpoint: listen on `ws://` and set the security in code with "
                + "`NetworkServerOptions.WithWebSocketSecurity`",
            ("net.listen", text)
        );

    [Fact]
    public void Listen_RefusesAPathNoListenerServes()
    {
        string longest = "/" + new string('a', 2047);
        NetworkServerOptions? options = Server(("net.listen", WebSocketListener + longest));
        if (options is not null)
            Assert.Equal(longest, options.Listeners[0].Path);

        AssertServerRefused("launch key `net.listen` needs", ("net.listen", WebSocketListener + longest + "a"));
        AssertServerRefused(
            "launch key `net.listen` needs",
            ("net.listen", WebSocketListener + "/" + string.Concat(Enumerable.Repeat(Secret, 400)))
        );
    }

    [Fact]
    public void WebSocketListener_IsLocalUntilTheGameSetsItsSecurity()
    {
        NetworkServerOptions? options = Server(("net.listen", "ws://127.0.0.1:0,ws://0.0.0.0:0"));
        if (options is null)
            return;

        using var server = new NativeNetworkHarness();
        NetException error = Assert.Throws<NetException>(() => server.StartServer(options));
        Assert.Contains("require a loopback address", error.Message);

        server.StartServer(options.WithWebSocketSecurity(WebSocketServerSecurity.BehindTlsProxy()));
        Assert.Equal(2, server.Invoke(session => session.BoundEndpoints).Count);
    }

    [Fact]
    public void Origins_ReachEveryWebSocketListener()
    {
        NetworkServerOptions? options = Server(
            ("net.listen", $"{WebSocketListener},{QuicListener},{WebSocketListener}/b"),
            ("net.ws.origins", "https://game.example, http://localhost:8080")
        );
        if (options is null)
            return;

        string[] expected = ["https://game.example", "http://localhost:8080"];
        Assert.Equal(expected, options.Listeners[0].AllowedOrigins);
        Assert.Empty(options.Listeners[1].AllowedOrigins);
        Assert.Equal(expected, options.Listeners[2].AllowedOrigins);
        Assert.Equal(
            expected,
            options.WithWebSocketSecurity(WebSocketServerSecurity.BehindTlsProxy()).Listeners[2].AllowedOrigins
        );
    }

    [Theory]
    [InlineData("")]
    [InlineData(Secret)]
    [InlineData("https://game.example,")]
    [InlineData("https://game.example,s3cret")]
    public void Origins_RefuseAnyOtherText(string text) =>
        AssertServerRefused(
            "launch key `net.ws.origins` needs at most 64",
            ("net.listen", WebSocketListener),
            ("net.ws.origins", text)
        );

    [Fact]
    public void Origins_AreAtMostSixtyFour()
    {
        static string Origins(int count) => string.Join(",", Enumerable.Repeat("https://game.example", count));

        NetworkServerOptions? options = Server(("net.listen", WebSocketListener), ("net.ws.origins", Origins(64)));
        if (options is not null)
            Assert.Equal(64, options.Listeners[0].AllowedOrigins.Count);
        AssertServerRefused(
            "launch key `net.ws.origins` needs at most 64",
            ("net.listen", WebSocketListener),
            ("net.ws.origins", Origins(65))
        );
    }

#if !ACACIA_BROWSER
    [Fact]
    public void Origin_HasAWebSchemeAndTheLengthAListenerTakes()
    {
        string longest = "https://" + new string('a', 2040);

        Assert.True(NetworkLaunch.IsOrigin("http://localhost:8080"));
        Assert.True(NetworkLaunch.IsOrigin(longest));
        Assert.False(NetworkLaunch.IsOrigin(longest + "a"));
        Assert.False(NetworkLaunch.IsOrigin("https://game.example\r"));
        Assert.False(NetworkLaunch.IsOrigin("https://game.example\n"));
        Assert.False(NetworkLaunch.IsOrigin("ftp://game.example"));
    }
#endif

    [Fact]
    public void KeysOfATransportThatDoesNotListen_AreNotRead()
    {
        Server(("net.listen", WebSocketListener), ("net.quic.identity", Secret));
        Server(("net.listen", QuicListener), ("net.ws.origins", Secret));
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void DevelopmentIdentity_StartsEveryQuicListenerAndIsPublished(bool asHost)
    {
        using var server = new NativeNetworkHarness();
        server.Invoke(_ =>
            WithLaunchValues([("net.listen", $"{QuicListener},{QuicListener}"), ("net.quic.identity", " dev ")], () =>
            {
                NetworkServerOptions options = NetworkServerOptions.FromLaunch(_authenticator);
                Assert.False(LaunchValues.TryGet("net.quic.pin", out string _));
                server.Invoke(session =>
                {
                    if (asHost)
                        session.StartHost(options);
                    else
                        session.StartServer(options);
                    return true;
                });

                Assert.True(LaunchValues.TryGet("net.quic.pin", out string pin));
                foreach (NetworkListener listener in options.Listeners)
                    Assert.Equal(Base64Url.Encode(listener.Identity!.CertificateChainDer[0].Span), pin);
            })
        );
    }

    [Fact]
    public void DevelopmentIdentity_StaysPublishedWhenOnlyTheWebSocketSecurityChanges()
    {
        using var server = new NativeNetworkHarness();
        server.Invoke(session =>
            WithLaunchValues(
                [("net.listen", $"{QuicListener},{WebSocketListener}"), ("net.quic.identity", "dev")],
                () =>
                {
                    session.StartServer(
                        NetworkServerOptions
                            .FromLaunch(_authenticator)
                            .WithWebSocketSecurity(WebSocketServerSecurity.BehindTlsProxy())
                    );
                    Assert.True(LaunchValues.TryGet("net.quic.pin", out string _));
                }
            )
        );
    }

    [Fact]
    public void ReplacedDevelopmentIdentity_IsNotPublished()
    {
        using var server = new NativeNetworkHarness();
        server.Invoke(session => WithLaunchValues([("net.listen", QuicListener), ("net.quic.identity", "dev")], () =>
            {
                using var identity = QuicLocalDevelopmentIdentity.Generate();
                session.StartServer(
                    NetworkServerOptions.FromLaunch(_authenticator).WithQuicIdentity(identity.ServerIdentity)
                );
                Assert.Single(session.BoundEndpoints);
                Assert.False(LaunchValues.TryGet("net.quic.pin", out string _));
            }));
    }

    [Fact]
    public void DevelopmentIdentity_IsNotPublishedByAStartThatFails()
    {
        using var server = new NativeNetworkHarness();
        server.Invoke(session =>
            WithLaunchValues([("net.listen", $"{QuicListener},ws://0.0.0.0:0"), ("net.quic.identity", "dev")], () =>
            {
                NetworkServerOptions options = NetworkServerOptions.FromLaunch(_authenticator);
                Assert.Throws<NetException>(() => session.StartServer(options));
                Assert.False(LaunchValues.TryGet("net.quic.pin", out string _));
            })
        );
    }

    [Fact]
    public void ServerWithoutLaunchValuesToPublishTo_StillRuns()
    {
        NetworkServerOptions? options = Server(("net.listen", QuicListener), ("net.quic.identity", "dev"));
        if (options is null)
            return;

        using var server = new NativeNetworkHarness();
        server.StartServer(options);
        Assert.True(server.IsServer);
    }

    [Fact]
    public void ServerWithoutAnIdentity_IsRefusedAndToldBothWaysToSetOne()
    {
        NetworkServerOptions? options = Server(("net.listen", $"{WebSocketListener},{QuicListener}"));
        if (options is null)
            return;

        using var server = new NativeNetworkHarness();
        NetException error = Assert.Throws<NetException>(() => server.StartServer(options));
        Assert.Equal(NetError.Transport, error.Error);
        Assert.Contains("`net.quic.identity`", error.Message);
        Assert.Contains("`NetworkServerOptions.WithQuicIdentity`", error.Message);
        Assert.False(server.IsServer);

        using var identity = QuicLocalDevelopmentIdentity.Generate();
        server.StartServer(options.WithQuicIdentity(identity.ServerIdentity));
        Assert.True(server.IsServer);
    }

    [Fact]
    public void Identity_IsReadFromPemFiles()
    {
        using var server = new NativeNetworkHarness();
        server.Invoke(session =>
        {
            if (!LaunchValuesAvailable)
                return false;
            using var identity = QuicLocalDevelopmentIdentity.Generate();
            string certificate = CertificateFile("certificate", identity);
            string key = PemFile("key", ("PRIVATE KEY", identity.ServerIdentity.ExportPrivateKeyDer()));
            WithLaunchValues([("net.listen", QuicListener), ("net.quic.identity", $"{certificate}, {key}")], () =>
            {
                NetworkServerOptions options = NetworkServerOptions.FromLaunch(_authenticator);
                session.StartServer(options);
                Assert.Equal(
                    identity.ServerIdentity.ExportCertificateChainDer(),
                    options.Listeners[0].Identity!.ExportCertificateChainDer()
                );
                Assert.False(LaunchValues.TryGet("net.quic.pin", out string _));
            });
            return true;
        });
    }

    [Theory]
    [InlineData("PRIVATE KEY")]
    [InlineData("RSA PRIVATE KEY")]
    [InlineData("EC PRIVATE KEY")]
    public void IdentityFiles_HoldAChainAndTheFirstKeyOfAnyKind(string label)
    {
        if (!LaunchValuesAvailable)
            return;

        using var first = QuicLocalDevelopmentIdentity.Generate();
        using var second = QuicLocalDevelopmentIdentity.Generate();
        byte[][] chain = [Certificate(first), Certificate(second)];
        string certificates = PemFile("chain", ("OTHER", [1]), ("CERTIFICATE", chain[0]), ("CERTIFICATE", chain[1]));
        string key = PemFile("key", ("EC PARAMETERS", [1]), (label, [1, 2, 3]), ("PRIVATE KEY", [4]));

        NetworkServerOptions? options = Server(
            ("net.listen", QuicListener),
            ("net.quic.identity", $"{certificates},{key}")
        );

        NetworkServerIdentity identity = options!.Listeners[0].Identity!;
        Assert.Equal(chain, identity.ExportCertificateChainDer());
        Assert.Equal([1, 2, 3], identity.ExportPrivateKeyDer());
    }

    [Fact]
    public void UnusableIdentity_IsRefusedWithoutRepeatingIt()
    {
        if (!LaunchValuesAvailable)
            return;

        using var identity = QuicLocalDevelopmentIdentity.Generate();
        byte[] der = Certificate(identity);
        string certificate = CertificateFile("certificate", identity);
        string key = PemFile("key", ("PRIVATE KEY", identity.ServerIdentity.ExportPrivateKeyDer()));
        string broken = TextFile("broken", "-----BEGIN s3cret\n");
        string brokenTail = TextFile("broken-tail", File.ReadAllText(certificate) + "\n-----BEGIN s3cret\n");
        string noCertificate = PemFile("no-certificate", ("CERTIFICATE", "s3cret"u8.ToArray()));
        string longChain = PemFile("long-chain", Enumerable.Repeat(("CERTIFICATE", der), 17).ToArray());
        string missing = Path.Combine(_files.FullName, "s3cret-missing");
        string tooLong = Path.Combine(_files.FullName, string.Concat(Enumerable.Repeat(Secret, 1000)));

        foreach (
            (string text, string problem) in new[]
            {
                ("", " needs `dev` or `<certificate file>,<key file>` in PEM"),
                (Secret, " needs `dev` or"),
                ($"{certificate},{key},{key}", " needs `dev` or"),
                ($"{missing},{key}", ": the certificate file cannot be read: it does not exist"),
                ($"{certificate},{missing}", ": the key file cannot be read: it does not exist"),
                ($"{certificate},", ": the key file cannot be read: its path is not valid"),
                ($"{tooLong},{key}", ": the certificate file cannot be read: reading it failed"),
                ($"{broken},{key}", ": the certificate file holds no PEM certificate chain"),
                ($"{brokenTail},{key}", ": the certificate file holds no PEM certificate chain"),
                ($"{noCertificate},{key}", ": the certificate file holds no PEM certificate chain"),
                ($"{key},{key}", ": the certificate file holds no PEM certificate chain"),
                ($"{certificate},{broken}", ": the key file holds no PEM private key"),
                ($"{certificate},{certificate}", ": the key file holds no PEM private key"),
                ($"{longChain},{key}", ": an identity is 1 to 16 certificates"),
            }
        )
        {
            AssertServerRefused(
                $"launch key `net.quic.identity`{problem}",
                ("net.listen", QuicListener),
                ("net.quic.identity", text)
            );
        }
    }

    [Theory]
    [InlineData("quic://[::1]:7777", "::1")]
    [InlineData("quic://play.example:7777", "play.example")]
    public void Connect_NamesTheServerItsCertificateIsFor(string text, string serverName)
    {
        NetworkClientOptions? options = Client(("net.connect", text));
        if (options is null)
            return;

        Assert.Equal(NetworkEndpoint.Parse(text), options.Endpoint);
        Assert.Equal(serverName, options.QuicTrust!.ServerName);
        Assert.Equal(QuicTrustKind.WebPki, options.QuicTrust.Kind);
    }

    [Theory]
    [InlineData("ws://127.0.0.1:80/game", NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment)]
    [InlineData("ws://play.example:80/", NetworkCredentialTransportPolicy.RequireEncryption)]
    [InlineData("wss://play.example:443/game", NetworkCredentialTransportPolicy.RequireEncryption)]
    public void Connect_TakesAWebSocketEndpointAndDoesNotReadTheQuicTrust(
        string text,
        NetworkCredentialTransportPolicy policy
    )
    {
        NetworkClientOptions? options = Client(("net.connect", text), ("net.quic.trust", Secret));
        if (options is null)
            return;

        Assert.Equal(NetworkEndpoint.Parse(text), options.Endpoint);
        Assert.Null(options.QuicTrust);
        Assert.Equal(policy, options.CredentialTransportPolicy);
    }

    [Theory]
    [InlineData("")]
    [InlineData(Secret)]
    [InlineData("quic://s3cret:0")]
    [InlineData("ws://s3cret:0/")]
    [InlineData("quic://s3cret:1,quic://s3cret:2")]
    [InlineData("quic://-s3cret-:1")]
    public void Connect_RefusesAnyOtherText(string text) =>
        AssertClientRefused("launch key `net.connect` needs one `quic://<host>:<port>`", ("net.connect", text));

    [Fact]
    public void ServerName_IsAnAddressOrADnsName()
    {
        string label = new('a', 63);
        string longest = $"{label}.{label}.{label}.{new string('a', 61)}";
        foreach (
            string name in new[] { "127.0.0.1", "::1", "localhost", "game_1.example.", "1.a", "0xg", label, longest }
        )
            Assert.True(NetworkLaunch.IsServerName(name), name);
        foreach (
            string name in new[]
            {
                "",
                ".",
                "a..b",
                "-a",
                "a-",
                "b\u00FCcher.example",
                "127.1",
                "example.1.",
                "a.0x",
                "a.0XfF",
                label + "a",
                longest + "a",
                longest + ".",
            }
        )
            Assert.False(NetworkLaunch.IsServerName(name), name);
    }

    [Fact]
    public void Trust_IsWebPkiUnlessACertificateIsPinned()
    {
        if (!LaunchValuesAvailable)
            return;

        (string, string) connect = ("net.connect", "quic://localhost:7777");
        QuicClientTrust named = Client(connect, ("net.quic.trust", "webpki"))!.QuicTrust!;
        Assert.Equal(QuicTrustKind.WebPki, named.Kind);

        using var identity = QuicLocalDevelopmentIdentity.Generate();
        byte[] certificate = Certificate(identity);
        QuicClientTrust pinned = Client(connect, ("net.quic.trust", Pin(certificate)))!.QuicTrust!;
        Assert.Equal(QuicTrustKind.PinnedCertificate, pinned.Kind);
        Assert.Equal("localhost", pinned.ServerName);
        Assert.Equal(certificate, Assert.Single(pinned.Certificates));

        foreach (
            string text in new[]
            {
                "",
                Secret,
                "pin:",
                "pin:s3cret!",
                Pin("s3cret"u8.ToArray()),
                Pin(certificate) + "=",
                Pin(certificate)["pin:".Length..],
            }
        )
        {
            AssertClientRefused(
                "launch key `net.quic.trust` needs `webpki` or `pin:<certificate>`",
                connect,
                ("net.quic.trust", text)
            );
        }
    }

    [Fact]
    public void Certificate_IsThreeSignedPartsAndNothingElse()
    {
        byte[] whole = [0x30, 0x07, 0x30, 0x00, 0x30, 0x00, 0x03, 0x01, 0x00];

        Assert.True(NetworkLaunch.IsCertificate(whole));
        Assert.False(NetworkLaunch.IsCertificate([]));
        Assert.False(NetworkLaunch.IsCertificate(whole[..^1]));
        Assert.False(NetworkLaunch.IsCertificate([.. whole, 0x00]));
        Assert.False(NetworkLaunch.IsCertificate([0x30, 0x04, 0x30, 0x00, 0x30, 0x00]));
        Assert.False(NetworkLaunch.IsCertificate([0x30, 0x09, 0x30, 0x00, 0x30, 0x00, 0x03, 0x01, 0x00, 0x05, 0x00]));
    }

    [Fact]
    public async Task ClientsOfBothTransports_ReachAServerThroughTheValuesItGivesOut()
    {
        if (!LaunchValuesAvailable)
            return;

        using var server = new NativeNetworkHarness();
        using var nativeClient = new NativeNetworkHarness();
        using var webSocketClient = NetSession.Create();
        var nativeReplies = new ConcurrentQueue<uint>();
        var webSocketReplies = new ConcurrentQueue<uint>();
        server.OnMessage<ChatLine>(
            (peer, line) =>
                server.Send(new Ack { Seq = uint.Parse(line.Text), Ok = 1 }, peer, ChannelKind.ReliableOrdered)
        );
        nativeClient.OnMessage<Ack>((_, ack) => nativeReplies.Enqueue(ack.Seq));
        webSocketClient.OnMessage<Ack>((_, ack) => webSocketReplies.Enqueue(ack.Seq));

        string pin = "";
        server.Invoke(session =>
            WithLaunchValues(
                [("net.listen", "quic://127.0.0.1:0,ws://127.0.0.1:0/game"), ("net.quic.identity", "dev")],
                () =>
                {
                    session.StartServer(NetworkServerOptions.FromLaunch(_authenticator));
                    Assert.True(LaunchValues.TryGet("net.quic.pin", out pin));
                }
            )
        );
        IReadOnlyList<NetworkEndpoint> bound = server.Invoke(session => session.BoundEndpoints);
        Assert.Equal(
            [$"quic://127.0.0.1:{bound[0].Port}", $"ws://127.0.0.1:{bound[1].Port}/game"],
            bound.Select(endpoint => endpoint.ToString())
        );
        Assert.DoesNotContain(bound, endpoint => endpoint.Port == 0);

        nativeClient.StartClient(Client(("net.connect", bound[0].ToString()), ("net.quic.trust", $"pin:{pin}"))!);
        webSocketClient.StartClient(Client(("net.connect", bound[1].ToString()))!);
        await TickUntil(() =>
            server.Connections.Count == 2
            && nativeClient.Connections.Count == 1
            && webSocketClient.Connections.Count == 1
        );
        nativeClient.Send(new ChatLine { Sender = "native", Text = "11" }, SendTarget.Server);
        webSocketClient.Send(new ChatLine { Sender = "websocket", Text = "22" }, SendTarget.Server);
        await TickUntil(() => !nativeReplies.IsEmpty && !webSocketReplies.IsEmpty);

        Assert.Equal([11u], nativeReplies);
        Assert.Equal([22u], webSocketReplies);
    }

    private static async Task TickUntil(Func<bool> done)
    {
        for (int i = 0; i < 400 && !done(); i++)
        {
            NetPump.Tick();
            await Task.Delay(5, TestContext.Current.CancellationToken);
        }
        Assert.True(done());
    }

    private NetworkServerOptions? Server(params (string Key, string Value)[] values)
    {
        NetworkServerOptions? options = null;
        WithLaunchValues(values, () => options = NetworkServerOptions.FromLaunch(_authenticator));
        return options;
    }

    private NetworkClientOptions? Client(params (string Key, string Value)[] values)
    {
        NetworkClientOptions? options = null;
        WithLaunchValues(values, () => options = NetworkClientOptions.FromLaunch(NewCredentials()));
        return options;
    }

    private NetworkCredentials NewCredentials()
    {
        using IssuedJoinTicket ticket = _issuer.Issue(Guid.NewGuid(), TimeSpan.FromSeconds(30));
        NetworkCredentials credentials = ticket.CreateCredentials();
        _credentials.Add(credentials);
        return credentials;
    }

    private void AssertServerRefused(string message, params (string Key, string Value)[] values) =>
        WithLaunchValues(values, () => AssertRefused(message, () => NetworkServerOptions.FromLaunch(_authenticator)));

    private void AssertClientRefused(string message, params (string Key, string Value)[] values) =>
        WithLaunchValues(values, () => AssertRefused(message, () => NetworkClientOptions.FromLaunch(NewCredentials())));

    private static void AssertRefused(string message, Func<object> read)
    {
        NetException error = Assert.Throws<NetException>(read);
        Assert.Equal(NetError.Transport, error.Error);
        Assert.Contains(message, error.Message);
        Assert.Null(error.InnerException);
        Assert.DoesNotContain(Secret, error.ToString());
    }

    private static byte[] Certificate(QuicLocalDevelopmentIdentity identity) =>
        identity.ServerIdentity.ExportCertificateChainDer()[0];

    private static string Pin(byte[] certificate) => $"pin:{Base64Url.Encode(certificate)}";

    private string CertificateFile(string name, QuicLocalDevelopmentIdentity identity) =>
        PemFile(name, ("CERTIFICATE", Certificate(identity)));

    private string PemFile(string name, params (string Label, byte[] Der)[] blocks) =>
        TextFile(name, string.Join("\n", blocks.Select(block => PemEncoding.WriteString(block.Label, block.Der))));

    private string TextFile(string name, string text)
    {
        string path = Path.Combine(_files.FullName, $"{Secret}-{name}");
        File.WriteAllText(path, text);
        return path;
    }

    private static bool LaunchValuesAvailable
    {
        get
        {
            if (
                !NativeFfiFixture.IsAvailable(
                    "network-launch",
                    "acacia_launch_values_get",
                    "acacia_launch_values_publish",
                    "acacia_launch_values_test_world_install",
                    "acacia_test_world_uninstall",
                    "acacia_error_get_last",
                    "acacia_error_clear"
                )
            )
                return false;
            return true;
        }
    }

    /// <summary>Run <paramref name="test"/> on this thread in a world with the launch values.</summary>
    private static bool WithLaunchValues((string Key, string Value)[] values, Action test)
    {
        if (!LaunchValuesAvailable)
            return false;

        ulong world = NativeMethods.acacia_launch_values_test_world_install(1);
        Assert.NotEqual(0ul, world);
        try
        {
            foreach ((string key, string value) in values)
                LaunchValues.Publish(key, value);
            test();
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
        return true;
    }
}
