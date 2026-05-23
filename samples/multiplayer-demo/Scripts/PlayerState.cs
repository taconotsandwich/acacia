// W8 multiplayer-demo: per-player replicated state.
//
// Exercises:
//   - [Replicated] field discovery by NetworkingGenerator
//   - NetworkIdentity auto-injection (recorded in
//     NetworkRegistration.ScriptsRequiringNetworkIdentity)
//   - NetworkIdentity.IsOwner / IsServer / IsClient managed predicates
//
// Field layout per the spec (the design notes C# API Surface section):
//   [Replicated] public Vector3 Position;
//   [Replicated] public float    Health;
//
// We add Ammo (predicted on the owning client) and Name (one-shot at
// spawn) to make the rest of the demo (NotifyAmmoCount, ChatSystem)
// non-trivial.

using System.Numerics;
using Acacia.Engine;

namespace Acacia.Samples.MultiplayerDemo;

public sealed partial class PlayerState : AcaciaScript
{
    [Replicated] public Vector3 Position;
    [Replicated] public float Health = 100f;
    [Replicated] public int Ammo = 12;

    // Set once at spawn; not declared [Replicated] so we don't pay diff
    // cost every tick. Real games would push this as a one-shot NetMessage.
    public string Name = "unknown";

    /// <summary>
    /// Source-generator auto-injects NetworkIdentity for any AcaciaScript
    /// with at least one [Replicated] field. Real engines would wire this
    /// via `[RequireComponent(typeof(NetworkIdentity))]`; until the engine
    /// W5 follow-up the demo carries its own reference.
    /// </summary>
    public NetworkIdentity Identity { get; } = new NetworkIdentity();

    /// <summary>True iff the local app owns this player (input applies here).</summary>
    public bool IsOwner => Identity.IsOwner;

    public string OneLineSummary() =>
        $"{Name}@{Position.X:F2},{Position.Y:F2},{Position.Z:F2} HP={Health:F0} Ammo={Ammo}";
}
