// End-to-end networking integration tests.
//
// Exercises the FFI, source-generator and managed API pipeline
// end-to-end. The "full pipeline" tests (in-process ping/pong over real
// QUIC, two-process ping/pong, NetEvent surface) require the native
// `acacia_net` cdylib to be loadable from the test process. That cdylib
// is produced by the `acacia-net-cdylib` crate and is *not*
// available to the bare `dotnet test` host today, so the network-touching
// tests are skipped in optional mode when `acacia_net` cannot be resolved. The
// wire-compatibility and pure-managed state-machine tests run
// unconditionally because they never cross the FFI boundary.
//
// References:
//   crates/acacia-net/examples/smoke.rs            -- the Rust-side pattern
//   crates/acacia-net-ffi/src/lib.rs               -- the C ABI we bind
//   crates/acacia-net/src/core/message.rs          -- the locked Rust hash
//   dotnet/Acacia/Engine/Networking/AcaciaNet.cs         -- the public managed API
//   dotnet/Acacia/Engine/Networking/NetSession.cs        -- the session backing
//   dotnet/Acacia/Engine/Networking/AcaciaNetPostcard.cs -- the postcard codec

using System.Runtime.InteropServices;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Networking;
using Acacia.SourceGenerator;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class NetworkingIntegrationTests : IDisposable
{
    private const string TestJoinAudience = "acacia-network-tests";
    private readonly JoinTicketSigningKey _joinTicketKey;
    private readonly JoinTicketIssuer _joinTicketIssuer;
    private readonly List<IDisposable> _authenticationResources = new();

    // -----------------------------------------------------------------------
    // Native-library probe. Returns true iff `acacia_net` is loadable from
    // this process; used as the gate for any test that crosses the FFI.
    // -----------------------------------------------------------------------

    private static readonly Lazy<NativeFfiProbeResult> NativeProbe = new(ProbeNativeAvailable);
    private static bool NativeAvailable => NativeFfiRequirement.Check("networking", () => NativeProbe.Value);

    private static NativeFfiProbeResult ProbeNativeAvailable()
    {
        // Probe the surface these tests actually use; the runtime may resolve
        // the library name partially (e.g. dlopen(NULL) finds the main
        // program but the per-symbol dlsym lookups fail later). We check
        // the symbols reached by ungated managed smoke tests so a missing
        // entry-point fails the probe rather than the test body.
        //
        string attemptedPath = Path.Combine(AppContext.BaseDirectory, NativeNetworkLibraryFileName());
        string? selectedPath = File.Exists(attemptedPath) ? attemptedPath : null;
        string[] attemptedPaths = [attemptedPath];
        const string exportName = "acacia_net_message_type_id_from_path";

        try
        {
            unsafe
            {
                ulong outId = 0;
                ReadOnlySpan<byte> path = "probe"u8;
                fixed (byte* p = path)
                {
                    uint hashStatus = NativeMethods.acacia_net_message_type_id_from_path(
                        (IntPtr)p,
                        path.Length,
                        (IntPtr)(&outId)
                    );
                    if (hashStatus != 0)
                    {
                        // Even the pure hashing path (which needs no world)
                        // failed. The cdylib is broken or not the version
                        // the tests target.
                        return NativeFfiProbeResult.Unavailable(
                            NativeFfiProbeFailure.ProbeFailed,
                            "networking",
                            selectedPath,
                            attemptedPaths,
                            exportName,
                            $"'{exportName}' returned status {hashStatus}"
                        );
                    }
                }
            }
            return NativeFfiProbeResult.Available("networking", selectedPath, attemptedPaths, exportName);
        }
        catch (DllNotFoundException error)
        {
            return NativeFfiProbeResult.Unavailable(
                NativeFfiProbeFailure.LibraryNotFound,
                "networking",
                selectedPath,
                attemptedPaths,
                null,
                $"{error.GetType().FullName}: {error.Message}"
            );
        }
        catch (EntryPointNotFoundException error)
        {
            return NativeFfiProbeResult.Unavailable(
                NativeFfiProbeFailure.ExportMissing,
                "networking",
                selectedPath,
                attemptedPaths,
                exportName,
                $"{error.GetType().FullName}: {error.Message}"
            );
        }
        catch (BadImageFormatException error)
        {
            return NativeFfiProbeResult.Unavailable(
                NativeFfiProbeFailure.LibraryLoadFailed,
                "networking",
                selectedPath,
                attemptedPaths,
                null,
                $"{error.GetType().FullName}: {error.Message}"
            );
        }
        catch (Exception error)
        {
            return NativeFfiProbeResult.Unavailable(
                NativeFfiProbeFailure.ProbeFailed,
                "networking",
                selectedPath,
                attemptedPaths,
                exportName,
                $"{error.GetType().FullName}: {error.Message}"
            );
        }
    }

    private static string NativeNetworkLibraryFileName()
    {
        if (RuntimeInformation.IsOSPlatform(OSPlatform.Windows))
            return "acacia_net.dll";
        if (RuntimeInformation.IsOSPlatform(OSPlatform.OSX))
            return "libacacia_net.dylib";
        return "libacacia_net.so";
    }

    // -----------------------------------------------------------------------
    // Per-test registration. Each test acquires a clean registry seat for
    // Ping and Pong; the registry itself is process-wide so a single
    // Register call survives subsequent tests. Idempotent.
    // -----------------------------------------------------------------------

    public NetworkingIntegrationTests()
    {
        byte[] secret = Enumerable
            .Range(1, JoinTicketSigningKey.SecretSize)
            .Select(static value => (byte)value)
            .ToArray();
        _joinTicketKey = JoinTicketSigningKey.FromBytes(7, secret);
        System.Security.Cryptography.CryptographicOperations.ZeroMemory(secret);
        _joinTicketIssuer = new JoinTicketIssuer(_joinTicketKey, TestJoinAudience);
        EnsureTestMessagesRegistered();
    }

    public void Dispose()
    {
        // Tear down the default session if a network-touching test created one.
        SessionManager.ResetDefault(null);
        for (int i = _authenticationResources.Count - 1; i >= 0; i--)
            _authenticationResources[i].Dispose();
        _joinTicketIssuer.Dispose();
        _joinTicketKey.Dispose();
    }

    private JoinTicketAuthenticator NewAuthenticator()
    {
        JoinTicketAuthenticator authenticator = new JoinTicketAuthenticator(
            _joinTicketKey,
            new JoinTicketValidationOptions { Audience = TestJoinAudience }
        );
        _authenticationResources.Add(authenticator);
        return authenticator;
    }

    private NetworkCredentials NewCredentials()
    {
        using IssuedJoinTicket ticket = _joinTicketIssuer.Issue(Guid.NewGuid(), TimeSpan.FromSeconds(30));
        NetworkCredentials credentials = ticket.CreateCredentials();
        _authenticationResources.Add(credentials);
        return credentials;
    }

    private NetworkServerOptions WebSocketServer(
        ushort port,
        string host = "127.0.0.1",
        string path = "/",
        WebSocketServerSecurity? security = null
    ) =>
        new(
            [NetworkListener.WebSocket(host, port, path, security ?? WebSocketServerSecurity.LocalDevelopment())],
            NewAuthenticator()
        );

    private NetworkClientOptions WebSocketClient(NetworkEndpoint endpoint) =>
        NetworkClientOptions.WebSocket(
            endpoint,
            NewCredentials(),
            endpoint.Secure
                ? NetworkCredentialTransportPolicy.RequireEncryption
                : NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment
        );

    private static int _registered;

    /// <summary>
    /// Register Ping and Pong with the type registry. Idempotent across tests.
    /// The encode/decode callbacks mirror exactly what the C# source generator
    /// emits for a `[NetMessage] struct { uint Seq; }`.
    ///
    /// <para>NetTypeRegistry.Register stores the encode/decode delegates in a
    /// managed dictionary BEFORE calling into the FFI to register the send
    /// channel. When the native library is unavailable, the managed
    /// dictionary entry is still installed (it's what wire-compat tests use)
    /// and only the FFI side-effect is lost; we swallow the resulting
    /// DllNotFoundException so the rest of the test fixture can construct.</para>
    /// </summary>
    private static void EnsureTestMessagesRegistered()
    {
        if (Interlocked.Exchange(ref _registered, 1) != 0)
            return;

        SafeRegister<Ping>(PingTypeId, PingEncode, PingDecode);
        SafeRegister<Pong>(PongTypeId, PongEncode, PongDecode);
    }

    private static void SafeRegister<T>(ulong typeId, EncodeDelegate<T> encode, DecodeDelegate<T> decode)
        where T : struct, INetMessage
    {
        try
        {
            NetTypeRegistry.Register<T>(typeId, ChannelKind.ReliableOrdered, encode, decode, encodeBufferHint: 16);
        }
        catch (DllNotFoundException)
        {
            // Managed dictionary entry still installed; FFI side-effect lost.
        }
        catch (EntryPointNotFoundException)
        {
            // Same as above.
        }
    }

    // The type id of the canonical type name, as the C# source generator
    // would emit it for a [NetMessage].
    public static readonly ulong PingTypeId = XxHash64.HashUtf8("Acacia.Engine.Tests.Ping");
    public static readonly ulong PongTypeId = XxHash64.HashUtf8("Acacia.Engine.Tests.Pong");

    private static int PingEncode(in Ping value, Span<byte> dest)
    {
        PostcardWriter w = new PostcardWriter(8);
        w.WriteU32(value.Seq);
        ReadOnlySpan<byte> bytes = w.AsSpan();
        bytes.CopyTo(dest);
        return bytes.Length;
    }

    private static bool PingDecode(ReadOnlySpan<byte> payload, out Ping value)
    {
        try
        {
            PostcardReader r = new PostcardReader(payload);
            value = new Ping { Seq = r.ReadU32() };
            return true;
        }
        catch (InvalidOperationException)
        {
            value = default;
            return false;
        }
    }

    private static int PongEncode(in Pong value, Span<byte> dest)
    {
        PostcardWriter w = new PostcardWriter(8);
        w.WriteU32(value.Seq);
        ReadOnlySpan<byte> bytes = w.AsSpan();
        bytes.CopyTo(dest);
        return bytes.Length;
    }

    private static bool PongDecode(ReadOnlySpan<byte> payload, out Pong value)
    {
        try
        {
            PostcardReader r = new PostcardReader(payload);
            value = new Pong { Seq = r.ReadU32() };
            return true;
        }
        catch (InvalidOperationException)
        {
            value = default;
            return false;
        }
    }

    // -----------------------------------------------------------------------
    // (3) Wire compatibility tests -- pure managed, no FFI required.
    //
    // These are the highest-confidence portion of the suite: they prove the
    // C# postcard encoder and the C# XxHash64 type ids produce
    // byte-identical output to the Rust side for fixed inputs. The Rust
    // side is locked at crates/acacia-net/src/tests/core/message/mod.rs::
    // message_type_id_snapshot_locked_value -- if either C# or Rust drifts,
    // one of these tests fires.
    // -----------------------------------------------------------------------

    [Fact]
    public void WireCompat_Ping_PostcardMatchesVarintU32()
    {
        // Rust:  postcard::to_allocvec(&Ping { seq: 42 }) -> [42]
        // postcard encodes unsigned integers as LEB128 varints, so a u32
        // below 128 costs a single byte and struct fields carry no framing.
        byte[] csharpBytes = PingEncode42();
        Assert.Equal(new byte[] { 42 }, csharpBytes);
    }

    [Fact]
    public void WireCompat_Pong_PostcardMatchesVarintU32()
    {
        Pong pong = new Pong { Seq = 7 };
        byte[] buf = new byte[16];
        int written = PongEncode(in pong, buf);
        byte[] csharpBytes = buf[..written];
        Assert.Equal(new byte[] { 7 }, csharpBytes);
    }

    [Fact]
    public void WireCompat_Ping_EncodeDecodeRoundTrip()
    {
        Ping original = new Ping { Seq = 0xDEADBEEF };
        byte[] buf = new byte[16];
        int written = PingEncode(in original, buf);
        Assert.True(PingDecode(buf.AsSpan(0, written), out Ping back));
        Assert.Equal(original.Seq, back.Seq);
    }

    [Fact]
    public void WireCompat_MessageTypeId_MatchesRustSnapshotProbe()
    {
        // The Rust side locks MessageTypeId::from_path("acacia_net::core::message",
        // "SnapshotProbe") in crates/acacia-net/src/tests/core/message/mod.rs::
        // message_type_id_snapshot_locked_value to 0x690d569cf5e12345.
        // Computing the same hash from C# proves the algorithms are bit-for-bit
        // identical and that no transformation has been applied to the input
        // bytes. This is the canonical Rust<->C# hash compatibility check.
        ulong csharpHash = XxHash64.HashUtf8("acacia_net::core::message::SnapshotProbe");
        Assert.Equal(0x690D569CF5E12345UL, csharpHash);
    }

    [Fact]
    public void WireCompat_MessageTypeId_IsStableAcrossRuns()
    {
        // The C# id is xxh64 of the canonical type name; the Rust side hashes
        // module_path!() + "::" + type_name, or "{namespace}.{TypeName}" for a
        // #[net_message(namespace = ...)] type. For the C# Ping declared at
        // namespace Acacia.Engine.Tests, the canonical name is
        // "Acacia.Engine.Tests.Ping".
        ulong a = XxHash64.HashUtf8("Acacia.Engine.Tests.Ping");
        ulong b = XxHash64.HashUtf8("Acacia.Engine.Tests.Ping");
        Assert.Equal(a, b);
        Assert.NotEqual(0UL, a);
        // The two distinct types must hash differently.
        Assert.NotEqual(PingTypeId, PongTypeId);
    }

    [Fact]
    public void WireCompat_RegistryRoundTripMatchesByteWiseEncoding()
    {
        // The registry-routed path (what NetSession.Send<T> uses) must produce
        // exactly the same bytes as the hand-call to the encoder. This proves
        // the production code path doesn't add framing or transformations.
        Ping ping = new Ping { Seq = 42 };
        byte[] viaRegistry = new byte[16];
        int writtenRegistry = NetTypeRegistry.Encode(in ping, viaRegistry);
        byte[] viaHelper = PingEncode42();

        Assert.Equal(viaHelper.Length, writtenRegistry);
        Assert.Equal(viaHelper, viaRegistry[..writtenRegistry]);
    }

    private static byte[] PingEncode42()
    {
        Ping ping = new Ping { Seq = 42 };
        byte[] buf = new byte[16];
        int written = PingEncode(in ping, buf);
        return buf[..written];
    }

    // -----------------------------------------------------------------------
    // (4) NetEvent / state-machine surface -- pure managed, no FFI.
    //
    // The state queries (IsServer/IsClient/IsHost) and the events
    // (ClientConnected/Disconnected) are managed-thread bookkeeping. We can
    // exercise the pre-lifecycle state without touching the native side.
    // -----------------------------------------------------------------------

    [Fact]
    public void StateMachine_FreshSession_IsNeitherServerNorClient()
    {
        using NetSession session = NetSession.Create();
        Assert.False(session.IsServer);
        Assert.False(session.IsClient);
        Assert.False(session.IsHost);
        Assert.Empty(session.Connections);
    }

    [Fact]
    public void StateMachine_DefaultSession_StartsInactive()
    {
        // The Network static facade routes through SessionManager.Default,
        // which lazily creates the default NetSession on first use.
        SessionManager.ResetDefault(null);
        Assert.False(Network.IsServer);
        Assert.False(Network.IsClient);
        Assert.False(Network.IsHost);
        Assert.Empty(Network.Connections);
    }

    [Fact]
    public void StateMachine_OnMessageReturnsDisposableToken()
    {
        // OnMessage is subscription bookkeeping until a transport is
        // explicitly started; it must not force native FFI registration
        // before the session knows whether it is QUIC or WebSocket.
        using NetSession session = NetSession.Create();
        IDisposable token = session.OnMessage<Ping>(static (_, _) => { });
        Assert.NotNull(token);
        token.Dispose();
        // Second dispose must be a no-op (token contract).
        token.Dispose();
    }

    [Fact]
    public void StateMachine_NetExceptionCarriesErrorCode()
    {
        // Pure-managed: the NetException type must surface the NetError it was
        // built with so callers can react to specific failure modes. The
        // constructor is internal; InternalsVisibleTo permits direct access.
        NetException ex = new NetException("fake context", new NetError.Backpressure());
        Assert.Equal(new NetError.Backpressure(), ex.Error);
        Assert.Contains("fake context", ex.Message);
    }

    [Fact]
    public void StateMachine_ChannelKindDiscriminantsMatchRustAbi()
    {
        // The ABI contract documents these discriminants. They are sent across
        // the wire as a single u8 in acacia_net_send_bytes; any drift here
        // produces silent mis-channeling between client and server.
        Assert.Equal((byte)0, (byte)ChannelKind.ReliableOrdered);
        Assert.Equal((byte)1, (byte)ChannelKind.ReliableUnordered);
        Assert.Equal((byte)2, (byte)ChannelKind.Unreliable);
    }

    [Fact]
    public void StateMachine_NetErrorDiscriminantsMatchFfiContract()
    {
        // From crates/acacia-net-ffi/src/lib.rs status code table.
        Assert.Equal(0u, (uint)NetStatusCode.Ok);
        Assert.Equal(100u, (uint)NetStatusCode.IO);
        Assert.Equal(101u, (uint)NetStatusCode.Codec);
        Assert.Equal(102u, (uint)NetStatusCode.Backpressure);
        Assert.Equal(103u, (uint)NetStatusCode.NotConnected);
        Assert.Equal(104u, (uint)NetStatusCode.Conflict);
        Assert.Equal(105u, (uint)NetStatusCode.Transport);
        Assert.Equal(106u, (uint)NetStatusCode.AuthRejected);
        Assert.Equal(107u, (uint)NetStatusCode.FrameTooLarge);
        Assert.Equal(110u, (uint)NetStatusCode.NetMissing);
        Assert.Equal(111u, (uint)NetStatusCode.WorldUnavailable);
    }

    [Fact]
    public void StateMachine_DisconnectReasonDiscriminantsMatchFfiContract()
    {
        // `FfiDisconnectReason` in crates/acacia-net-ffi/src/lib.rs.
        DisconnectReason[] reasons =
        [
            new DisconnectReason.LocalClose(),
            new DisconnectReason.RemoteClose(),
            new DisconnectReason.Lost("timed out"),
            new DisconnectReason.AuthRejected("ticket was redeemed"),
        ];
        for (byte code = 0; code < reasons.Length; code++)
        {
            Assert.Equal(code, reasons[code].Code);
            Assert.Equal(reasons[code], DisconnectReason.FromCode(code, reasons[code].Text));
        }
        Assert.Equal(new DisconnectReason.Lost("later reason"), DisconnectReason.FromCode(4, "later reason"));
    }

    [Fact]
    public void NetErrorKeepsTheDetailAndSizeOfANativeFailure()
    {
        NetError[] errors =
        [
            new NetError.IO("what went wrong"),
            new NetError.Codec("what went wrong"),
            new NetError.Backpressure(),
            new NetError.NotConnected(),
            new NetError.Conflict(),
            new NetError.Transport("what went wrong"),
            new NetError.AuthRejected("what went wrong"),
            new NetError.FrameTooLarge(70_000),
        ];
        for (int i = 0; i < errors.Length; i++)
            Assert.Equal(errors[i], NetError.FromStatus((uint)(100 + i), "what went wrong", 70_000));
        Assert.Equal(
            new NetError.Transport("no session"),
            NetError.FromStatus((uint)NetStatusCode.NetMissing, "no session", 0)
        );
        Assert.Contains("70000", errors[^1].ToString(), StringComparison.Ordinal);
    }

    [Fact]
    public void StateMachine_SendTargetDiscriminantsMatchFfiContract()
    {
        Assert.Equal((byte)0, (byte)SendTarget.Server);
        Assert.Equal((byte)1, (byte)SendTarget.All);
        Assert.Equal((byte)2, (byte)SendTarget.AllExceptOwner);
        Assert.Equal((byte)3, (byte)SendTarget.Single);
    }
}
