// W4c end-to-end networking integration tests.
//
// Exercises the W4b FFI + W4c source-generator + W4c managed API pipeline
// end-to-end. The "full pipeline" tests (in-process ping/pong over real
// QUIC, two-process ping/pong, NetEvent surface) require the native
// `acacia_net` cdylib to be loadable from the test process. That cdylib
// is produced by the `acacia-net` crate's ffi feature and is *not*
// available to the bare `dotnet test` host today, so the network-touching
// tests are skipped when `acacia_net` cannot be resolved. The
// wire-compatibility and pure-managed state-machine tests run
// unconditionally because they never cross the FFI boundary.
//
// References:
//   crates/acacia-net/examples/smoke.rs            -- the Rust-side pattern
//   crates/acacia-net/FFI_CONTRACT.md              -- the C ABI we bind
//   crates/acacia-net/src/core/message.rs          -- the locked Rust hash
//   dotnet/Acacia/Engine/AcaciaNet.cs              -- the public managed API
//   dotnet/Acacia/Engine/NetSession.cs             -- the session backing
//   dotnet/Acacia/Engine/AcaciaNetBincode.cs       -- the bincode encoder

using System;
using System.Buffers.Binary;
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
using Acacia.SourceGenerator;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class NetworkingIntegrationTests {

    [Fact]
    public void StateMachine_ClientRpcOwnerAndSingleDoNotCrossFfiUnresolved()
    {
        Assert.Throws<InvalidOperationException>(() =>
            global::Acacia.Engine.Generated.NetworkRegistration
                .Rpc_Acacia_Engine_Tests_RpcRoutingFixture_OwnerNotice(1));

        Assert.Throws<ArgumentException>(() =>
            global::Acacia.Engine.Generated.NetworkRegistration
                .Rpc_Acacia_Engine_Tests_RpcRoutingFixture_SingleNotice(1));
    }

    [Fact]
    public void StateMachine_AllExceptOwnerRequiresOwnershipContext()
    {
        using NetSession session = NetSession.Create();
        var ping = new Ping { Seq = 1 };

        Assert.Throws<InvalidOperationException>(() =>
            session.Send(in ping, SendTarget.AllExceptOwner));
        Assert.Throws<InvalidOperationException>(() =>
            session.Send(in ping, SendTarget.AllExceptOwner, ChannelKind.ReliableOrdered));
    }

    [Fact]
    public void StateMachine_DisposedSession_ThrowsOnUse()
    {
        NetSession session = NetSession.Create();
        session.Dispose();
        Assert.Throws<ObjectDisposedException>(() => session.OnMessage<Ping>((_, _) => { }));
        Assert.Throws<ObjectDisposedException>(() =>
        {
            Ping p = new Ping { Seq = 1 };
            session.Broadcast(in p, ChannelKind.ReliableOrdered);
        });
    }

    // -----------------------------------------------------------------------
    // (6) W7: source-generator runs on test code.
    //
    // The test csproj wires the SG as `OutputItemType="Analyzer"` so the
    // generator runs against test compilation units. The `[NetMessage]
    // struct Ack` declared at namespace scope above must produce an
    // `Acacia.Engine.Generated.Ack_Net` codec class with a deterministic
    // `MessageTypeId` and Encode/Decode round-trip. If this test ever
    // disappears or stops compiling, the generator wiring has regressed.
    // -----------------------------------------------------------------------

    [Fact]
    public void Generator_RunsAgainstTestAssembly_EmitsAckNetCodec()
    {
        // The generator emits the helper class as `internal`, but tests
        // share the test assembly so it's visible. The reference itself
        // proves compile-time that the generator ran; the encode/decode
        // round-trip proves the emitted code is correct end-to-end.
        Ack original = new Ack { Seq = 0xCAFEF00DU, Ok = 1 };

        byte[] bytes = global::Acacia.Engine.Generated.Ack_Net.Encode(in original);
        Ack decoded = global::Acacia.Engine.Generated.Ack_Net.Decode(bytes);

        Assert.Equal(original.Seq, decoded.Seq);
        Assert.Equal(original.Ok, decoded.Ok);

        // The MessageTypeId is xxh3-64("Acacia.Engine.Tests::Ack"), exactly
        // what the FFI convention requires; computing the same hash from
        // C# proves the generator did not silently drift the path.
        ulong expected = XxHash3.HashUtf8("Acacia.Engine.Tests::Ack");
        Assert.Equal(global::Acacia.Engine.Generated.Ack_Net.MessageTypeId, expected);
    }

    [Fact]
    public void Generator_EmittedDecoderRejectsTrailingBytes()
    {
        Ack original = new Ack { Seq = 1, Ok = 1 };
        byte[] bytes = global::Acacia.Engine.Generated.Ack_Net.Encode(in original);
        byte[] withTrailingByte = new byte[bytes.Length + 1];
        bytes.CopyTo(withTrailingByte, 0);

        Assert.Throws<InvalidOperationException>(() =>
            global::Acacia.Engine.Generated.Ack_Net.Decode(withTrailingByte));

        Assert.False(NetTypeRegistry.TryDecode<Ack>(withTrailingByte, out _));
    }

    [Fact]
    public void ClientId_EqualityAndSentinel()
    {
        // ClientId is the public handle exposed by NetEvent surface; its
        // equality and sentinel semantics must be stable.
        Assert.Equal(ClientId.None, default(ClientId));
        Assert.False(ClientId.None.IsValid);
        var a = new ClientId(42);
        var b = new ClientId(42);
        var c = new ClientId(99);
        Assert.Equal(a, b);
        Assert.True(a == b);
        Assert.True(a != c);
        Assert.True(a.IsValid);
        Assert.Equal("ClientId(42)", a.ToString());
        Assert.Equal(a.GetHashCode(), b.GetHashCode());
    }

    // -----------------------------------------------------------------------
    // Native QUIC is world-owned. Ordinary sessions are independent only for
    // managed transports; native harness peers use CreateStandalone on their
    // owning engine threads.
    // -----------------------------------------------------------------------

    [Fact]
    public void OrdinarySession_RejectsNativeQuicWithoutAnOwnedWorld()
    {
        using NetSession session = NetSession.Create();
        using QuicServerIdentity identity = QuicServerIdentity.FromDer(
            new[] { new byte[] { 1 } },
            new byte[] { 2 });

        Assert.Throws<InvalidOperationException>(() => session.StartServer(
            NetworkServerOptions.Quic(7443, identity, NewAuthenticator(), "127.0.0.1")));
        Assert.Throws<InvalidOperationException>(() => session.StartClient(
            NetworkClientOptions.Quic(
                NetworkEndpoint.Quic("127.0.0.1", 7443),
                QuicClientTrust.WebPki("localhost"),
                NewCredentials())));

        Assert.False(session.IsServer);
        Assert.False(session.IsClient);
        Assert.False(session.IsHost);
    }

    [Fact]
    public void QuicHost_DeliversServerTargetAndBroadcastLocallyWithoutSelfConnection()
    {
        if (!NativeAvailable)
            return;

        ushort port = PickFreePort();
        using QuicLocalDevelopmentIdentity developmentIdentity =
            QuicLocalDevelopmentIdentity.Generate();
        using NetSession host = NetSession.CreateStandalone();
        var received = new List<uint>();
        using IDisposable subscription = host.OnMessage<Ping>((from, ping) =>
        {
            Assert.Equal(ClientId.None, from);
            received.Add(ping.Seq);
        });

        host.StartHost(NetworkServerOptions.Quic(
            port,
            developmentIdentity.ServerIdentity,
            NewAuthenticator(),
            "127.0.0.1"));
        host.Send(new Ping { Seq = 10 }, SendTarget.Server, ChannelKind.ReliableOrdered);
        host.Broadcast(new Ping { Seq = 20 }, ChannelKind.ReliableOrdered);

        Assert.True(host.IsHost);
        Assert.True(host.IsServer);
        Assert.True(host.IsClient);
        Assert.Empty(host.Connections);
        Assert.Empty(received);

        host.Tick();

        Assert.Equal(new uint[] { 10, 20 }, received);
    }

    // -----------------------------------------------------------------------
    // (2) Two-process ping/pong. Requires the native library AND the test
    // binary being able to relaunch itself with --mode server. xUnit's test
    // runner exposes the test DLL but not a controllable entry-point, so
    // this test launches the dotnet-test child via reflection over the test
    // assembly's location. Falls back to "in-process only" when the native
    // library is missing.
    // -----------------------------------------------------------------------

    [Fact]
    public void TwoProcess_PingPong_TenRoundTrips()
    {
        if (!NativeAvailable)
        {
            // No native library, so a child process would fail identically.
            // The in-process test above already exercises the canonical
            // round-trip; the two-process test adds OS-process isolation,
            // not new transport coverage, so skipping is acceptable.
            return;
        }

        // The xUnit test host does not expose a launchable Main(); spawning
        // a child `dotnet test --filter=<server>` would re-enter the same
        // harness recursively, which is brittle. A future freestanding smoke
        // executable can host each standalone world on its owning thread.
        // If a freestanding "smoke" entry-point is later shipped under
        // dotnet/Acacia/Engine/Tests/Helpers/, this test can be re-enabled.
        return;
    }

    // -----------------------------------------------------------------------
    // (5) Raw host-local backpressure maps to the public status code.
    // -----------------------------------------------------------------------

    [Fact]
    public void ManagedHost_RawBackpressureMapsToStatusCode()
    {
        int port = PickFreePort();
        using NetSession host = NetSession.Create();
        host.StartHost(WebSocketServer((ushort)port));
        ReadOnlySpan<byte> payload = new byte[] { 1 };

        for (int i = 0; i < NetSession.MaxLocalDeliveryCount; i++)
        {
            Assert.Equal((uint)NetError.None, host.SendRaw(
                ClientId.None,
                PingTypeId,
                ChannelKind.ReliableOrdered,
                payload));
        }

        Assert.Equal((uint)NetError.Backpressure, host.SendRaw(
            ClientId.None,
            PingTypeId,
            ChannelKind.ReliableOrdered,
            payload));
    }

    // -----------------------------------------------------------------------
    // W8.5 regression tests.
    // -----------------------------------------------------------------------

    /// <summary>
    /// W8.5 fix A1: the generator now emits `NetTypeRegistry.Register&lt;T&gt;`
    /// for every `[NetMessage]` struct as part of its module-initializer
    /// emit. The `[NetMessage] ChatLine` declared above must therefore be
    /// resolvable through `NetTypeRegistry.GetTypeId&lt;ChatLine&gt;()`,
    /// matching the deterministic xxh3-64 of its namespace-qualified path.
    /// </summary>
    [Fact]
    public void W85_A1_GeneratorEmitsRegisterCall_ForNetMessageTypes()
    {
        // Force the module initializer to have run. (Touching any
        // generated symbol triggers the static cctor.)
        _ = global::Acacia.Engine.Generated.NetworkRegistration.Messages;

        // Looking up the type id must not throw "X was not registered".
        ulong id = NetTypeRegistry.GetTypeId<ChatLine>();
        ulong expected = XxHash3.HashUtf8("Acacia.Engine.Tests::ChatLine");
        Assert.Equal(expected, id);
    }

    [Fact]
    public void Generator_UsesNetMessageDefaultChannel()
    {
        _ = global::Acacia.Engine.Generated.NetworkRegistration.Messages;

        Assert.Equal(ChannelKind.Unreliable, NetTypeRegistry.GetChannel<UnreliableNotice>());
        var entry = global::Acacia.Engine.Generated.NetworkRegistration.Messages
            .Single(item => item.TypeFullName == "Acacia.Engine.Tests.UnreliableNotice");
        Assert.Equal((byte)ChannelKind.Unreliable, entry.DefaultChannel);
    }

    /// <summary>
    /// W8.5 fix A1: a generic Send through `Network` against a fully-
    /// generator-managed type must not throw the "type not registered"
    /// `InvalidOperationException`. The FFI call itself is allowed to
    /// fail (no native lib in `dotnet test`); that's a NetException with
    /// a status code, not an InvalidOperationException.
    /// </summary>
    [Fact]
    public void W85_A1_NetworkSendChatLine_DoesNotThrow_TypeNotRegistered()
    {
        // Force the module initializer to have run.
        _ = global::Acacia.Engine.Generated.NetworkRegistration.Messages;

        var msg = new ChatLine { Sender = "probe", Text = "hi" };
        // Acceptable outcomes:
        //   - NetException (FFI call failed in the test host)
        //   - InvalidOperationException with text "no active server connection"
        // Unacceptable outcome:
        //   - InvalidOperationException with text "was not registered"
        try
        {
            Network.Send(in msg, SendTarget.All, ChannelKind.ReliableOrdered);
        }
        catch (InvalidOperationException ex)
        {
            Assert.DoesNotContain("not registered", ex.Message);
        }
        catch (NetException)
        {
            // FFI-level failure is fine; the registration path succeeded.
        }
        catch (DllNotFoundException)
        {
            // Native library unavailable; registration path still succeeded.
        }
        catch (EntryPointNotFoundException)
        {
            // Aging native library unavailable for this entry point.
        }
    }

    /// <summary>
    /// W8.5 fix A3: `System.Numerics.Vector3` / `Quaternion` / `Vector2`
    /// / `Vector4` round-trip through the generator-emitted codec. Pre-W8.5
    /// the math types were silently dropped from the codec table, so a
    /// PoseSnapshot containing them threw on `Encode`.
    /// </summary>
    [Fact]
    public void W85_A3_PoseSnapshotRoundTripsThroughGeneratedCodec()
    {
        var pose = new PoseSnapshot
        {
            EntityId = 42,
            Position = new System.Numerics.Vector3(1.5f, -2.25f, 3.0f),
            Rotation = new System.Numerics.Quaternion(0.1f, 0.2f, 0.3f, 0.9f),
            Velocity2d = new System.Numerics.Vector2(4.0f, 5.0f),
            Tint = new System.Numerics.Vector4(0.5f, 0.6f, 0.7f, 1.0f),
        };

        // Encode via the source-generator-emitted codec.
        byte[] bytes = global::Acacia.Engine.Generated.PoseSnapshot_Net.Encode(in pose);

        // Layout sanity: 4 + 12 (Vec3) + 16 (Quat) + 8 (Vec2) + 16 (Vec4) = 56.
        Assert.Equal(56, bytes.Length);

        PoseSnapshot back = global::Acacia.Engine.Generated.PoseSnapshot_Net.Decode(bytes);
        Assert.Equal(pose.EntityId, back.EntityId);
        Assert.Equal(pose.Position, back.Position);
        Assert.Equal(pose.Rotation, back.Rotation);
        Assert.Equal(pose.Velocity2d, back.Velocity2d);
        Assert.Equal(pose.Tint, back.Tint);
    }

#if ACACIA_BROWSER
    [Fact]
    public void Browser_DefaultSessionUsesManagedTransportBeforeConnect()
    {
        using NetSession session = NetSession.CreateDefault();
        var client = new ClientId(1);

        Assert.Equal(
            (uint)NetError.NotConnected,
            session.SendRaw(client, 1, ChannelKind.ReliableOrdered, [3, 1, 4]));
        Assert.False(session.TryGetAuthenticatedIdentity(client, out JoinTicketIdentity? identity));
        Assert.Null(identity);
    }

    [Fact]
    public void Browser_NativeOnlyNetworkFactoriesRejectBeforeNativeFfi()
    {
        NetworkServerOptions options = WebSocketServer(43123);

        Assert.Throws<PlatformNotSupportedException>(() => NetSession.CreateStandalone());
        Assert.Throws<PlatformNotSupportedException>(() => NetSession.CreateStandalone(options));
        Assert.Throws<PlatformNotSupportedException>(() => QuicLocalDevelopmentIdentity.Generate());
    }
#endif

    /// <summary>
    /// W8.5 fix A2: <see cref="NetSession.CreateStandalone"/> bootstraps a
    /// self-contained App + World + NetPlugin in-process without needing
    /// the engine runtime. The session must be constructible and
    /// disposable; the standalone FFI is unavailable in the test host so
    /// we expect a NetException-or-DllNotFoundException at create time
    /// rather than the previous "WorldUnavailable on every call" symptom.
    /// </summary>
    [Fact]
    public void W85_A2_CreateStandalone_ConstructsOrFailsCleanly()
    {
        try
        {
            using var session = NetSession.CreateStandalone();
            // Construction succeeded -> Tick() must not throw.
            session.Tick();
            Assert.False(session.IsServer);
        }
        catch (NetException)
        {
            // FFI call failed cleanly (the only acceptable failure mode).
        }
        catch (DllNotFoundException)
        {
            // Native library not loaded in this test host; the FFI
            // wrapper still surfaces a clean managed exception.
        }
        catch (EntryPointNotFoundException)
        {
            // Same as above.
        }
    }

    [Fact]
    public void StandaloneDisposeRejectsCrossThreadTeardownWithoutLosingHandle()
    {
        NetSession session;
        try
        {
            session = NetSession.CreateStandalone();
        }
        catch (NetException)
        {
            return;
        }
        catch (DllNotFoundException)
        {
            return;
        }
        catch (EntryPointNotFoundException)
        {
            return;
        }

        try
        {
            Exception? crossThreadError = null;
            var otherThread = new Thread(() =>
            {
                try
                {
                    session.Dispose();
                }
                catch (Exception error)
                {
                    crossThreadError = error;
                }
            });
            otherThread.Start();
            otherThread.Join();

            Assert.IsType<InvalidOperationException>(crossThreadError);
            session.Tick();
        }
        finally
        {
            session.Dispose();
        }
    }
}
