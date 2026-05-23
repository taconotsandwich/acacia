// W8 multiplayer-demo: WASD input + client-side prediction.
//
// Demonstrates the spec's predicted-movement requirement:
//   - Local owner reads WASD-equivalent input (scripted in the demo so a
//     headless process can drive it deterministically) and applies the
//     translation to its local PlayerState every tick. This is the
//     "client prediction" lane.
//   - Client emits MoveIntent NetMessage to the server containing the
//     same delta + a monotonically-increasing sequence number.
//   - Server applies the same delta authoritatively and broadcasts the
//     resulting authoritative PlayerState back via the [Replicated]
//     channel (in the real engine: replication diffs; in the demo: a
//     PositionSnapshot NetMessage).
//   - On the client, when the authoritative snapshot arrives with a
//     known sequence, we compare to the predicted-history slot. A
//     mismatch larger than `ReconcileThreshold` triggers reconciliation
//     (snap to authoritative + replay queued inputs).
//
// In a headless demo the actual reconciliation primitive only matters
// when bytes are flowing; in managed-only mode the prediction loop still
// runs and prints its decisions so reviewers can see the algorithm
// without the wire.

using System;
using System.Collections.Generic;
using System.Numerics;
using Acacia.Engine;

namespace Acacia.Samples.MultiplayerDemo;

public sealed partial class PlayerController : AcaciaScript
{
    /// <summary>Acceptance band before we treat the server snapshot as a reconcile-trigger.</summary>
    public const float ReconcileThreshold = 0.10f;

    public float MoveSpeed = 4.0f;

    /// <summary>
    /// When the FFI never wired up (no Rust runtime), <see cref="PlayerState.IsOwner"/>
    /// is always false because it consults Network.IsServer. Force the
    /// prediction lane to fire anyway so the demo's headless mode still
    /// exercises predict + reconcile. REPORT.md API gap #4.
    /// </summary>
    public bool ForceLocalOwner = false;

    private PlayerState? _state;
    private uint _nextInputSeq;

    /// <summary>Saved inputs awaiting server acknowledgement.</summary>
    private readonly Queue<PendingInput> _pending = new();

    public void Bind(PlayerState state) => _state = state;

    private readonly struct PendingInput
    {
        public readonly uint Seq;
        public readonly Vector3 Delta;
        public readonly Vector3 PredictedAfter;
        public PendingInput(uint seq, Vector3 delta, Vector3 predictedAfter)
        {
            Seq = seq; Delta = delta; PredictedAfter = predictedAfter;
        }
    }

    /// <summary>
    /// Client-side: convert input axes to a translation, apply locally,
    /// emit a MoveIntent. Returns the NetMessage the caller should Send.
    /// </summary>
    [Client]
    public MoveIntent? PredictLocalMovement(Vector2 wasd, float deltaSeconds)
    {
        if (_state == null) return null;
        if (!_state.IsOwner && !ForceLocalOwner) return null;  // non-owner clients don't predict

        Vector3 delta = new Vector3(wasd.X, 0, wasd.Y) * MoveSpeed * deltaSeconds;
        if (delta.LengthSquared() < 1e-9f) return null;

        // Apply prediction immediately for snappy feel.
        _state.Position += delta;
        uint seq = ++_nextInputSeq;
        _pending.Enqueue(new PendingInput(seq, delta, _state.Position));

        // Spammy: print only the first 3, then every 60th to keep logs readable.
        if (seq <= 3 || seq % 60 == 0)
            Log.Info($"[Controller][client] predicted move seq={seq} " +
                     $"delta=({delta.X:F3},{delta.Y:F3},{delta.Z:F3}) " +
                     $"-> pos=({_state.Position.X:F2},{_state.Position.Y:F2},{_state.Position.Z:F2})");

        return new MoveIntent { Seq = seq, DeltaX = delta.X, DeltaY = delta.Y, DeltaZ = delta.Z };
    }

    /// <summary>
    /// Server-side: validate + apply the client's intent. The server is
    /// authoritative -- it can reject impossible deltas (e.g. teleports).
    /// </summary>
    [Server]
    public Vector3 ApplyServerMovement(MoveIntent intent)
    {
        if (_state == null) return Vector3.Zero;

        Vector3 delta = new Vector3(intent.DeltaX, intent.DeltaY, intent.DeltaZ);
        float frameMax = MoveSpeed * 0.10f;  // 10x physics tick is the cap
        if (delta.Length() > frameMax)
        {
            Log.Warn($"[Controller][server] rejecting seq={intent.Seq} as too large " +
                     $"(|d|={delta.Length():F3} > {frameMax:F3}); clamping");
            delta = Vector3.Normalize(delta) * frameMax;
        }

        _state.Position += delta;
        Log.Info($"[Controller][server] applied seq={intent.Seq} -> " +
                 $"authoritative pos=({_state.Position.X:F2},{_state.Position.Y:F2},{_state.Position.Z:F2})");
        return _state.Position;
    }

    /// <summary>
    /// Client-side reconciliation. Compares the authoritative snapshot to
    /// our predicted slot for the matching sequence; rolls back and
    /// replays remaining pending inputs on mismatch.
    /// </summary>
    [Client]
    public void Reconcile(uint ackedSeq, Vector3 authoritativePos)
    {
        if (_state == null) return;

        // Discard everything older than the acked seq.
        while (_pending.Count > 0 && _pending.Peek().Seq < ackedSeq)
            _pending.Dequeue();

        if (_pending.Count == 0)
        {
            // No prediction history for this seq -- accept authoritative directly.
            _state.Position = authoritativePos;
            Log.Info($"[Controller][client] reconcile seq={ackedSeq}: no pending, " +
                     $"snapped to ({authoritativePos.X:F2},{authoritativePos.Y:F2},{authoritativePos.Z:F2})");
            return;
        }

        PendingInput head = _pending.Peek();
        if (head.Seq != ackedSeq)
            return;

        float divergence = Vector3.Distance(head.PredictedAfter, authoritativePos);
        if (divergence > ReconcileThreshold)
        {
            // Mismatch -- rewind to authoritative, replay all *remaining*
            // pending inputs (the ones after `ackedSeq` that the server
            // hasn't acknowledged yet).
            Log.Warn($"[Controller][client] RECONCILE seq={ackedSeq} divergence={divergence:F3} " +
                     $"predicted=({head.PredictedAfter.X:F2},{head.PredictedAfter.Y:F2},{head.PredictedAfter.Z:F2}) " +
                     $"auth=({authoritativePos.X:F2},{authoritativePos.Y:F2},{authoritativePos.Z:F2})");
            _pending.Dequeue();  // remove the now-confirmed head
            _state.Position = authoritativePos;
            // Replay any newer pending inputs (none in this simple demo).
            foreach (PendingInput pend in _pending)
            {
                _state.Position += pend.Delta;
            }
        }
        else
        {
            // Match within tolerance: just drop the now-acked input.
            _pending.Dequeue();
            Log.Info($"[Controller][client] reconcile seq={ackedSeq}: OK (div={divergence:F3})");
        }
    }
}

/// <summary>
/// Client -> server input message. Fields are bincode-encoded by the
/// NetworkingGenerator-emitted <c>MoveIntent_Net</c> codec.
/// </summary>
[NetMessage]
public struct MoveIntent : INetMessage
{
    public uint Seq;
    public float DeltaX;
    public float DeltaY;
    public float DeltaZ;

    /// <summary>"Empty" probe used to keep the wire warm without changing state.</summary>
    public static MoveIntent NoOp => new MoveIntent { Seq = 0, DeltaX = 0, DeltaY = 0, DeltaZ = 0 };
}

/// <summary>
/// Server -> client authoritative snapshot acknowledging a MoveIntent.
/// Carries the last seq the server processed plus the resulting position.
/// </summary>
[NetMessage]
public struct PositionSnapshot : INetMessage
{
    public uint AckedSeq;
    public float X;
    public float Y;
    public float Z;
}
