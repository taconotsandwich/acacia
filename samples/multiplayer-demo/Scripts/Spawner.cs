// W8 multiplayer-demo: pickup spawner.
//
// Exercises:
//   - [ServerOnly] class-level attribute: NetworkingGenerator emits an
//     entry into NetworkRegistration.SideRestrictions; the engine's
//     script runtime would mask Start/Update/OnDestroy on the client
//     side. We don't have a script runtime here, but the metadata is
//     still emitted and we expose it via NetworkRegistration.ScriptSide.
//   - [Server] method on a server-only class (redundant but exercises
//     the path that the generator's SideMethodEntry table records).
//
// Pickup spawning runs every two seconds, picks a random position, and
// broadcasts a PickupSpawned NetMessage so every client sees the new
// world object.

using System;
using System.Collections.Generic;
using System.Numerics;
using Acacia.Engine;

namespace Acacia.Samples.MultiplayerDemo;

[ServerOnly]
public sealed partial class Spawner : AcaciaScript
{
    private const float IntervalSeconds = 2.0f;

    private float _untilNextSpawn = IntervalSeconds;
    private uint _nextPickupId = 1;
    private readonly Random _rng = new Random(1337);
    private readonly List<PickupSpawned> _spawned = new();

    public IReadOnlyList<PickupSpawned> Spawned => _spawned;

    /// <summary>
    /// Drive one tick of the spawn cadence. Returns the pickup that was
    /// spawned this tick (caller broadcasts it) or null when not due.
    /// </summary>
    [Server]
    public PickupSpawned? TickServer(float deltaSeconds)
    {
        _untilNextSpawn -= deltaSeconds;
        if (_untilNextSpawn > 0) return null;

        _untilNextSpawn = IntervalSeconds;
        float x = (float)(_rng.NextDouble() * 10.0 - 5.0);
        float z = (float)(_rng.NextDouble() * 10.0 - 5.0);
        var pickup = new PickupSpawned
        {
            PickupId = _nextPickupId++,
            X = x,
            Y = 0f,
            Z = z,
            Kind = (byte)PickupKind.Ammo,
        };
        _spawned.Add(pickup);
        Log.Info($"[Spawner][server] spawned pickup#{pickup.PickupId} " +
                 $"({pickup.X:F2},{pickup.Y:F2},{pickup.Z:F2}) kind={(PickupKind)pickup.Kind}");
        return pickup;
    }
}

public enum PickupKind : byte
{
    Ammo = 0,
    Health = 1,
}

/// <summary>Broadcast when the server spawns a pickup.</summary>
[NetMessage]
public struct PickupSpawned : INetMessage
{
    public uint PickupId;
    public float X;
    public float Y;
    public float Z;
    public byte Kind;
}
