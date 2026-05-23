// W8 multiplayer-demo: server-authoritative combat.
//
// Exercises:
//   - [ServerRpc]  on RequestFire(Vector3 dir): client -> server,
//     dispatch through NetworkRegistration.Rpc_*_RequestFire.
//   - [ClientRpc(target: RpcTarget.All)]    on PlayMuzzleFlash: server -> every client.
//   - [ClientRpc(target: RpcTarget.Owner)]  on NotifyAmmoCount:  server -> originating client.
//   - [ClientRpc(target: RpcTarget.Others)] on AnnounceHit:      server -> non-owners.
//
// All four RPCs return void per ACACIA102.
// The methods carry server-side cooldown/ammo checks so the generator's
// "method body is allowed to do real work" expectation is exercised.

using System;
using System.Numerics;
using Acacia.Engine;

namespace Acacia.Samples.MultiplayerDemo;

public sealed partial class Combat : AcaciaScript
{
    private const float FireCooldownSeconds = 0.4f;

    private float _serverCooldownRemaining;
    private PlayerState? _owner;

    public void Bind(PlayerState owner) => _owner = owner;

    /// <summary>Drive cooldown decay each tick (server-side).</summary>
    [Server]
    public void TickServer(float deltaSeconds)
    {
        if (_serverCooldownRemaining > 0)
            _serverCooldownRemaining = Math.Max(0, _serverCooldownRemaining - deltaSeconds);
    }

    /// <summary>
    /// Client -> Server: "I want to fire in direction `dir`". The server
    /// validates cooldown + ammo, deducts ammo, broadcasts the muzzle flash
    /// to all clients, and tells the originating client their new ammo
    /// count.
    ///
    /// NOTE: This overload takes a <c>Vector3</c> directly -- the
    /// NetworkingGenerator silently drops it because the [ClassifyNetField]
    /// routine only understands primitives (REPORT.md API gap #3). The
    /// <c>RequestFireUnpacked</c> sibling carries the same logic with
    /// <c>(float x, float y, float z)</c> so the generator emits the RPC
    /// dispatcher and the demo can actually invoke the path.
    /// </summary>
    [ServerRpc]
    public void RequestFire(Vector3 dir)
    {
        if (_owner == null)
        {
            Log.Warn("[Combat] RequestFire arrived with no PlayerState bound");
            return;
        }

        if (_serverCooldownRemaining > 0)
        {
            Log.Info($"[Combat][server] RequestFire denied for {_owner.Name}: " +
                     $"cooldown remaining {_serverCooldownRemaining:F2}s");
            return;
        }
        if (_owner.Ammo <= 0)
        {
            Log.Info($"[Combat][server] RequestFire denied for {_owner.Name}: empty mag");
            return;
        }

        _owner.Ammo -= 1;
        _serverCooldownRemaining = FireCooldownSeconds;

        Log.Info($"[Combat][server] {_owner.Name} fires dir=({dir.X:F2},{dir.Y:F2},{dir.Z:F2}); " +
                 $"ammo now {_owner.Ammo}, cooldown {FireCooldownSeconds:F2}s");

        // Side effects fan out via [ClientRpc].
        PlayMuzzleFlash(_owner.Position);
        NotifyAmmoCount(_owner.Ammo);
        AnnounceHit(_owner.Name, dir);
    }

    /// <summary>Server -> every client: play the VFX at <c>pos</c>.
    /// Generator-incompatible variant; see RequestFire doc.</summary>
    [ClientRpc(target: RpcTarget.All)]
    public void PlayMuzzleFlash(Vector3 pos)
    {
        Log.Info($"[Combat][client:all] muzzle flash at ({pos.X:F2},{pos.Y:F2},{pos.Z:F2})");
    }

    /// <summary>Generator-compatible (primitive args) variant.</summary>
    [ClientRpc(target: RpcTarget.All)]
    public void PlayMuzzleFlashUnpacked(float x, float y, float z)
    {
        Log.Info($"[Combat][client:all] muzzle flash at ({x:F2},{y:F2},{z:F2})");
    }

    /// <summary>
    /// Generator-compatible variant of RequestFire. Real game devs would
    /// expect the Vector3 overload to work; this is the workaround.
    /// </summary>
    [ServerRpc]
    public void RequestFireUnpacked(float dx, float dy, float dz)
    {
        RequestFire(new Vector3(dx, dy, dz));
    }

    /// <summary>Server -> owning client only: HUD ammo update.</summary>
    [ClientRpc(target: RpcTarget.Owner)]
    public void NotifyAmmoCount(int count)
    {
        Log.Info($"[Combat][client:owner] HUD ammo updated -> {count}");
    }

    /// <summary>Server -> non-owning clients: "<c>shooter</c> just fired".
    /// Generator-incompatible due to Vector3 param.</summary>
    [ClientRpc(target: RpcTarget.Others)]
    public void AnnounceHit(string shooter, Vector3 dir)
    {
        Log.Info($"[Combat][client:others] {shooter} fired dir=({dir.X:F2},{dir.Y:F2},{dir.Z:F2})");
    }

    /// <summary>Generator-compatible variant of AnnounceHit.</summary>
    [ClientRpc(target: RpcTarget.Others)]
    public void AnnounceHitUnpacked(string shooter, float dx, float dy, float dz)
    {
        Log.Info($"[Combat][client:others] {shooter} fired dir=({dx:F2},{dy:F2},{dz:F2})");
    }
}
