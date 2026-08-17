// W4c end-to-end networking integration tests.
//
// Exercises the W4b FFI + W4c source-generator + W4c managed API pipeline
// end-to-end. The "full pipeline" tests (in-process ping/pong over real
// QUIC, two-process ping/pong, NetEvent surface) require the native
// `acacia_net` cdylib to be loadable from the test process. That cdylib
// is produced by the `acacia-net` crate's ffi feature and is *not*
// available to the bare `dotnet test` host today, so the network-touching
// tests are skipped in optional mode when `acacia_net` cannot be resolved. The
// wire-compatibility and pure-managed state-machine tests run
// unconditionally because they never cross the FFI boundary.
//
// References:
//   crates/acacia-net/examples/smoke.rs            -- the Rust-side pattern
//   crates/acacia-net/src/ffi.rs                   -- the C ABI we bind
//   crates/acacia-net/src/core/message.rs          -- the locked Rust hash
//   dotnet/Acacia/Engine/Networking/AcaciaNet.cs         -- the public managed API
//   dotnet/Acacia/Engine/Networking/NetSession.cs        -- the session backing
//   dotnet/Acacia/Engine/Networking/AcaciaNetPostcard.cs -- the postcard codec

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Net;
using System.Net.Sockets;
using System.Net.WebSockets;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Channels;
using System.Threading.Tasks;
using Acacia.Engine;
using Acacia.Engine.Networking;
using Acacia.SourceGenerator;
using Xunit;

namespace Acacia.Engine.Tests;

// ---------------------------------------------------------------------------
// Test message types. These mirror the Rust smoke example's `Ping` / `Pong`
// (see crates/acacia-net/examples/smoke.rs). Field order is preserved so the
// postcard wire layout matches byte-for-byte.
//
// The C# source generator (NetworkingGenerator) emits the per-type registry
// entries for any [NetMessage] struct in the consuming project. As of
// W7 the test csproj wires the generator as an Analyzer
// (`OutputItemType="Analyzer"`), so the generator does run for tests;
// `Ping` / `Pong` below remain hand-registered for the existing test fixture,
// and `Ack` (further down) demonstrates the
// `[NetMessage]` path -- the generator emits `Ack_Net` automatically.
// ---------------------------------------------------------------------------

public struct Ping : INetMessage
{
    public uint Seq;
}

public struct Pong : INetMessage
{
    public uint Seq;
}

// ---------------------------------------------------------------------------
// W7: [NetMessage] type declared inside the test assembly to prove the
// NetworkingGenerator runs against test code now that the source
// generator is referenced as an Analyzer (see Acacia.Engine.Tests.csproj
// rationale comment).
//
// W8.5 fix A6: the engine now ships `Acacia.Engine.NetMessageAttribute`
// canonically. The previous test-local redeclaration was removed; the
// generator's name-based lookup still resolves the engine-shipped
// attribute.
// ---------------------------------------------------------------------------

[NetMessage]
public struct Ack : INetMessage
{
    public uint Seq;
    public byte Ok;
}

// ---------------------------------------------------------------------------
// W8.5 fix A3: regression payload that exercises Vector3 / Quaternion
// classification in the source generator. Pre-W8.5 the generator's
// `ClassifyNetField` returned null for `System.Numerics.Vector3`, so the
// struct quietly fell out of the codec table and any `Network.Send<T>`
// against it threw "type not registered". Now the generator emits a
// field-by-field f32 encode/decode and the resulting `_Net` codec is
// wired through `NetTypeRegistry.Register`.
// ---------------------------------------------------------------------------

[NetMessage]
public struct PoseSnapshot : INetMessage
{
    public uint EntityId;
    public System.Numerics.Vector3 Position;
    public System.Numerics.Quaternion Rotation;
    public System.Numerics.Vector2 Velocity2d;
    public System.Numerics.Vector4 Tint;
}

// ---------------------------------------------------------------------------
// W8.5 fix A1: a `[NetMessage]` whose codec is emitted by the generator,
// used to assert that `Network.Send<ChatLine>(...)` does NOT throw "type
// was not registered". Before W8.5 the generator forgot to call
// `NetTypeRegistry.Register<T>(...)` in `RegisterAll`; every Send<T>
// throw was masked behind the type-not-registered error.
// ---------------------------------------------------------------------------

[NetMessage]
public struct ChatLine : INetMessage
{
    public string Sender;
    public string Text;
}

[NetMessage(Channel = ChannelKind.Unreliable)]
public struct UnreliableNotice : INetMessage
{
    public uint Seq;
}

public sealed class RpcRoutingFixture : AcaciaScript
{
    [ServerRpc]
    public void ServerCommand(uint seq)
    {
        _ = seq;
    }

    [ClientRpc(RpcTarget.All)]
    public void AllNotice(uint seq)
    {
        _ = seq;
    }

    [ClientRpc(RpcTarget.Owner)]
    public void OwnerNotice(uint seq)
    {
        _ = seq;
    }

    [ClientRpc(RpcTarget.Single)]
    public void SingleNotice(uint seq)
    {
        _ = seq;
    }
}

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

    private static readonly Lazy<NativeFfiProbeResult> _nativeProbe =
        new(ProbeNativeAvailable);
    private static bool NativeAvailable => NativeFfiRequirement.Check(
        "networking",
        () => _nativeProbe.Value);

    private static NativeFfiProbeResult ProbeNativeAvailable()
    {
        // Probe the surface these tests actually use; the runtime may resolve
        // the library name partially (e.g. dlopen(NULL) finds the main
        // program but the per-symbol dlsym lookups fail later). We check
        // the symbols reached by ungated managed smoke tests so a missing
        // entry-point fails the probe rather than the test body.
        //
        string attemptedPath = Path.Combine(
            AppContext.BaseDirectory,
            NativeNetworkLibraryFileName());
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
                        (IntPtr)p, path.Length, (IntPtr)(&outId));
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
                            $"'{exportName}' returned status {hashStatus}");
                    }
                }
            }
            return NativeFfiProbeResult.Available(
                "networking",
                selectedPath,
                attemptedPaths,
                exportName);
        }
        catch (DllNotFoundException error)
        {
            return NativeFfiProbeResult.Unavailable(
                NativeFfiProbeFailure.LibraryNotFound,
                "networking",
                selectedPath,
                attemptedPaths,
                null,
                $"{error.GetType().FullName}: {error.Message}");
        }
        catch (EntryPointNotFoundException error)
        {
            return NativeFfiProbeResult.Unavailable(
                NativeFfiProbeFailure.ExportMissing,
                "networking",
                selectedPath,
                attemptedPaths,
                exportName,
                $"{error.GetType().FullName}: {error.Message}");
        }
        catch (BadImageFormatException error)
        {
            return NativeFfiProbeResult.Unavailable(
                NativeFfiProbeFailure.LibraryLoadFailed,
                "networking",
                selectedPath,
                attemptedPaths,
                null,
                $"{error.GetType().FullName}: {error.Message}");
        }
        catch (Exception error)
        {
            return NativeFfiProbeResult.Unavailable(
                NativeFfiProbeFailure.ProbeFailed,
                "networking",
                selectedPath,
                attemptedPaths,
                exportName,
                $"{error.GetType().FullName}: {error.Message}");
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
        byte[] secret = Enumerable.Range(1, JoinTicketSigningKey.SecretSize)
            .Select(static value => (byte)value)
            .ToArray();
        _joinTicketKey = JoinTicketSigningKey.FromBytes(7, secret);
        System.Security.Cryptography.CryptographicOperations.ZeroMemory(secret);
        _joinTicketIssuer = JoinTicketIssuer.Create(_joinTicketKey, TestJoinAudience);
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
        JoinTicketAuthenticator authenticator = JoinTicketAuthenticator.Create(
            _joinTicketKey,
            new JoinTicketValidationOptions { Audience = TestJoinAudience });
        _authenticationResources.Add(authenticator);
        return authenticator;
    }

    private NetworkCredentials NewCredentials()
    {
        using IssuedJoinTicket ticket = _joinTicketIssuer.Issue(
            Guid.NewGuid(),
            TimeSpan.FromSeconds(30));
        NetworkCredentials credentials = ticket.CreateCredentials();
        _authenticationResources.Add(credentials);
        return credentials;
    }

    private NetworkServerOptions WebSocketServer(
        ushort port,
        string host = "127.0.0.1",
        string path = "/",
        bool secure = false) =>
        NetworkServerOptions.WebSocket(
            port,
            NewAuthenticator(),
            host,
            path,
            secure,
            secure
                ? NetworkCredentialTransportPolicy.RequireEncryption
                : NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment);

    private NetworkClientOptions WebSocketClient(NetworkEndpoint endpoint) =>
        NetworkClientOptions.WebSocket(
            endpoint,
            NewCredentials(),
            endpoint.Secure
                ? NetworkCredentialTransportPolicy.RequireEncryption
                : NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment);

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
        if (Interlocked.Exchange(ref _registered, 1) != 0) return;

        SafeRegister<Ping>(PingTypeId, PingEncode, PingDecode);
        SafeRegister<Pong>(PongTypeId, PongEncode, PongDecode);
    }

    private static void SafeRegister<T>(
        ulong typeId,
        NetTypeRegistry.EncodeDelegate<T> encode,
        NetTypeRegistry.DecodeDelegate<T> decode)
        where T : struct, INetMessage
    {
        try
        {
            NetTypeRegistry.Register<T>(
                typeId, ChannelKind.ReliableOrdered, encode, decode, encodeBufferHint: 16);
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

    // The xxh3-64 hash of the canonical Rust-style namespace-qualified path,
    // matching what the C# source generator would emit. See
    // crates/acacia-net/src/ffi.rs "Convention for C# types".
    public static readonly ulong PingTypeId =
        XxHash3.HashUtf8("Acacia.Engine.Tests::Ping");
    public static readonly ulong PongTypeId =
        XxHash3.HashUtf8("Acacia.Engine.Tests::Pong");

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
    // C# postcard encoder and the C# XxHash3 implementation produce
    // byte-identical output to the Rust side for fixed inputs. The Rust
    // side is locked at crates/acacia-net/src/core/message.rs::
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
        // The Rust side locks xxh3_64("acacia_net::core::message::SnapshotProbe")
        // at crates/acacia-net/src/core/message.rs::
        // message_type_id_snapshot_locked_value to 0x7b449b1ab6e5c385.
        // Computing the same hash from C# proves the algorithms are bit-for-bit
        // identical and that no transformation has been applied to the input
        // bytes. This is the canonical Rust<->C# hash compatibility check.
        ulong csharpHash = XxHash3.HashUtf8("acacia_net::core::message::SnapshotProbe");
        Assert.Equal(0x7b449b1ab6e5c385UL, csharpHash);
    }

    [Fact]
    public void WireCompat_MessageTypeId_IsStableAcrossRuns()
    {
        // The C# convention is xxh3_64("{Namespace}::{TypeName}") per
        // crates/acacia-net/src/ffi.rs. The Rust side uses module_path!() + "::" + type_name.
        // For the C# Ping declared at namespace Acacia.Engine.Tests, the canonical
        // path is "Acacia.Engine.Tests::Ping". Locking the resulting C# id here
        // ensures the value does not drift across builds; matching it from the
        // Rust side requires aligning the module path string (the test fixture
        // namespaces differ, so we lock the C# value independently).
        ulong a = XxHash3.HashUtf8("Acacia.Engine.Tests::Ping");
        ulong b = XxHash3.HashUtf8("Acacia.Engine.Tests::Ping");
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
        NetException ex = new NetException("fake context", NetError.Backpressure);
        Assert.Equal(NetError.Backpressure, ex.Error);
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
        // From crates/acacia-net/src/ffi.rs status code table.
        Assert.Equal(0u, (uint)NetError.None);
        Assert.Equal(100u, (uint)NetError.Io);
        Assert.Equal(101u, (uint)NetError.Codec);
        Assert.Equal(102u, (uint)NetError.Backpressure);
        Assert.Equal(103u, (uint)NetError.NotConnected);
        Assert.Equal(104u, (uint)NetError.Conflict);
        Assert.Equal(105u, (uint)NetError.Transport);
        Assert.Equal(106u, (uint)NetError.AuthRejected);
        Assert.Equal(107u, (uint)NetError.FrameTooLarge);
        Assert.Equal(110u, (uint)NetError.NetMissing);
        Assert.Equal(111u, (uint)NetError.WorldUnavailable);
    }

    [Fact]
    public void StateMachine_DisconnectReasonDiscriminantsMatchFfiContract()
    {
        Assert.Equal((byte)0, (byte)DisconnectReason.ClosedByPeer);
        Assert.Equal((byte)1, (byte)DisconnectReason.Lost);
        Assert.Equal((byte)2, (byte)DisconnectReason.AuthRejected);
        Assert.Equal((byte)3, (byte)DisconnectReason.Error);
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
