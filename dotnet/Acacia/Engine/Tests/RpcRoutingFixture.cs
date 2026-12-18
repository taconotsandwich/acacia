using Acacia.Engine.Networking;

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

namespace Acacia.Engine.Tests;

public sealed partial class RpcRoutingFixture : AcaciaScript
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
