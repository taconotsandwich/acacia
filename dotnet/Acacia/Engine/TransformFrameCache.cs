using System.Numerics;

namespace Acacia.Engine;

internal static class TransformFrameCache
{
    [ThreadStatic]
    private static FrameState? _state;

    [ThreadStatic]
    internal static Exception? EndFailureForTests;

    [ThreadStatic]
    internal static Action<
        IReadOnlyDictionary<ulong, FfiTransform2D>,
        IReadOnlyDictionary<ulong, FfiTransform3D>
    >? FlushOverrideForTests;

    internal static bool IsActive => _state is { Depth: > 0 };

    internal static void BeginPhase()
    {
        if (_state is not null)
            throw new InvalidOperationException("A transform phase cannot begin inside another transform scope.");
        _state = new FrameState { PhaseActive = true };
    }

    internal static void EndPhase()
    {
        var state = _state;
        if (state == null)
            return;
        if (!state.PhaseActive || state.Depth != 0)
            throw new InvalidOperationException("A transform phase ended with an active callback scope.");
        try
        {
            Flush(state.PhaseDirtyLocal2D, state.PhaseDirtyLocal3D);
            Exception? testFailure = EndFailureForTests;
            EndFailureForTests = null;
            if (testFailure is not null)
                throw testFailure;
        }
        finally
        {
            _state = null;
        }
    }

    internal static void Begin()
    {
        var state = _state;
        if (state == null)
        {
            _state = new FrameState { Depth = 1 };
            return;
        }

        if (state.Depth == 0)
        {
            state.ClearCallback();
        }
        state.Depth++;
    }

    internal static void End()
    {
        var state = _state;
        if (state == null)
            return;

        state.Depth--;
        if (state.Depth > 0)
            return;

        if (state.PhaseActive)
        {
            foreach (var (bits, transform) in state.DirtyLocal2D)
            {
                state.PhaseDirtyLocal2D[bits] = transform;
                state.PhaseLatestLocal2D[bits] = transform;
            }
            foreach (var (bits, transform) in state.DirtyLocal3D)
            {
                state.PhaseDirtyLocal3D[bits] = transform;
                state.PhaseLatestLocal3D[bits] = transform;
            }
            state.ClearCallback();
            return;
        }

        try
        {
            Exception? testFailure = EndFailureForTests;
            EndFailureForTests = null;
            Flush(state.DirtyLocal2D, state.DirtyLocal3D);
            if (testFailure is not null)
                throw testFailure;
        }
        finally
        {
            _state = null;
        }
    }

    internal static void Discard()
    {
        _state = null;
    }

    internal static void ResetForPlayExit()
    {
        _state = null;
        EndFailureForTests = null;
        FlushOverrideForTests = null;
    }

    internal static void DiscardCallback()
    {
        var state = _state;
        if (state == null)
            return;
        state.Depth = 0;
        state.ClearCallback();
        if (!state.PhaseActive)
            _state = null;
    }

    internal static bool TryReadLocal2D(Entity entity, out FfiTransform2D transform)
    {
        var state = _state;
        if (state != null)
        {
            ulong key = entity.Bits;
            if (state.DirtyLocal2D.TryGetValue(key, out transform))
                return true;
            if (state.Local2D.TryGetValue(key, out transform))
                return true;
            if (state.PhaseLatestLocal2D.TryGetValue(key, out transform))
                return true;
        }

        transform = default;
        return false;
    }

    internal static void StoreLocal2D(Entity entity, FfiTransform2D transform)
    {
        _state?.Local2D.TryAdd(entity.Bits, transform);
    }

    internal static bool TryQueueLocal2D(Entity entity, FfiTransform2D transform)
    {
        var state = _state;
        if (state == null)
            return false;

        ulong key = entity.Bits;
        if (state.DirtyLocal2D.TryGetValue(key, out var dirty) && Same(dirty, transform))
            return true;
        if (state.Local2D.TryGetValue(key, out var current) && Same(current, transform))
            return true;
        if (state.PhaseLatestLocal2D.TryGetValue(key, out var pending) && Same(pending, transform))
        {
            state.Local2D[key] = transform;
            return true;
        }

        state.DirtyLocal2D[key] = transform;
        state.Local2D[key] = transform;
        state.World2D.Clear();
        return true;
    }

    internal static bool TryReadWorld2D(Entity entity, out FfiTransform2D transform)
    {
        var state = _state;
        if (state != null && state.World2D.TryGetValue(entity.Bits, out transform))
            return true;

        CommitPendingWrites();

        transform = default;
        return false;
    }

    internal static void StoreWorld2D(Entity entity, FfiTransform2D transform)
    {
        _state?.World2D.TryAdd(entity.Bits, transform);
    }

    internal static bool TryReadLocal3D(Entity entity, out FfiTransform3D transform)
    {
        var state = _state;
        if (state != null)
        {
            ulong key = entity.Bits;
            if (state.DirtyLocal3D.TryGetValue(key, out transform))
                return true;
            if (state.Local3D.TryGetValue(key, out transform))
                return true;
            if (state.PhaseLatestLocal3D.TryGetValue(key, out transform))
                return true;
        }

        transform = default;
        return false;
    }

    internal static void StoreLocal3D(Entity entity, FfiTransform3D transform)
    {
        _state?.Local3D.TryAdd(entity.Bits, transform);
    }

    internal static bool TryQueueLocal3D(Entity entity, FfiTransform3D transform)
    {
        var state = _state;
        if (state == null)
            return false;

        ulong key = entity.Bits;
        if (state.DirtyLocal3D.TryGetValue(key, out var dirty) && Same(dirty, transform))
            return true;
        if (state.Local3D.TryGetValue(key, out var current) && Same(current, transform))
            return true;
        if (state.PhaseLatestLocal3D.TryGetValue(key, out var pending) && Same(pending, transform))
        {
            state.Local3D[key] = transform;
            return true;
        }

        state.DirtyLocal3D[key] = transform;
        state.Local3D[key] = transform;
        state.World3D.Clear();
        return true;
    }

    internal static bool TryReadWorld3D(Entity entity, out FfiTransform3D transform)
    {
        var state = _state;
        if (state != null && state.World3D.TryGetValue(entity.Bits, out transform))
            return true;

        CommitPendingWrites();

        transform = default;
        return false;
    }

    internal static void StoreWorld3D(Entity entity, FfiTransform3D transform)
    {
        _state?.World3D.TryAdd(entity.Bits, transform);
    }

    internal static int PendingLocal2DWriteCountForTests => _state?.DirtyLocal2D.Count ?? 0;

    internal static int PendingLocal3DWriteCountForTests => _state?.DirtyLocal3D.Count ?? 0;

    internal static int PendingPhaseLocal2DWriteCountForTests => _state?.PhaseDirtyLocal2D.Count ?? 0;

    internal static int PendingPhaseLocal3DWriteCountForTests => _state?.PhaseDirtyLocal3D.Count ?? 0;

    /// <summary>
    /// Hand every pending write to native, earlier callbacks' first. Native composes world
    /// poses and copies local ones from the writes it holds, so it must hold them all before
    /// it is read or before a teleport. The current callback keeps the writes made
    /// before this point even when it throws afterwards.
    /// </summary>
    internal static void CommitPendingWrites()
    {
        var state = _state;
        if (state == null)
            return;

        if (state.PhaseDirtyLocal2D.Count > 0 || state.PhaseDirtyLocal3D.Count > 0)
        {
            Flush(state.PhaseDirtyLocal2D, state.PhaseDirtyLocal3D);
            state.PhaseDirtyLocal2D.Clear();
            state.PhaseDirtyLocal3D.Clear();
        }

        if (state.DirtyLocal2D.Count == 0 && state.DirtyLocal3D.Count == 0)
            return;
        Flush(state.DirtyLocal2D, state.DirtyLocal3D);
        if (state.PhaseActive)
        {
            foreach (var (bits, transform) in state.DirtyLocal2D)
                state.PhaseLatestLocal2D[bits] = transform;
            foreach (var (bits, transform) in state.DirtyLocal3D)
                state.PhaseLatestLocal3D[bits] = transform;
        }
        state.DirtyLocal2D.Clear();
        state.DirtyLocal3D.Clear();
    }

    /// <summary>Forget the world poses read so far, which a hierarchy change can move.</summary>
    internal static void ForgetWorldPoses()
    {
        var state = _state;
        if (state == null)
            return;
        state.World2D.Clear();
        state.World3D.Clear();
    }

    internal static void RecordTeleport2D(Entity entity, FfiTransform2D transform)
    {
        var state = _state;
        if (state == null)
            return;
        state.Local2D[entity.Bits] = transform;
        if (state.PhaseActive)
            state.PhaseLatestLocal2D[entity.Bits] = transform;
        state.World2D.Clear();
    }

    internal static void RecordTeleport3D(Entity entity, FfiTransform3D transform)
    {
        var state = _state;
        if (state == null)
            return;
        state.Local3D[entity.Bits] = transform;
        if (state.PhaseActive)
            state.PhaseLatestLocal3D[entity.Bits] = transform;
        state.World3D.Clear();
    }

    private static void Flush(
        IReadOnlyDictionary<ulong, FfiTransform2D> dirtyLocal2D,
        IReadOnlyDictionary<ulong, FfiTransform3D> dirtyLocal3D
    )
    {
        if (FlushOverrideForTests is { } flushOverride)
        {
            flushOverride(dirtyLocal2D, dirtyLocal3D);
            return;
        }
        if (dirtyLocal2D.Count > 0)
        {
            var transforms = new Transform2D[dirtyLocal2D.Count];
            var values = new (Vector2 Position, float Rotation, Vector2 Scale)[dirtyLocal2D.Count];
            int i = 0;
            foreach (var (bits, transform) in dirtyLocal2D)
            {
                transforms[i] = Transform2D.For(new Entity(bits));
                values[i] = (
                    new Vector2(transform.Position.X, transform.Position.Y),
                    transform.Rotation,
                    new Vector2(transform.Scale.X, transform.Scale.Y)
                );
                i++;
            }

            Transform2D.SetLocalTransforms(transforms, values);
        }

        if (dirtyLocal3D.Count > 0)
        {
            var transforms = new Transform3D[dirtyLocal3D.Count];
            var values = new NodePose3D[dirtyLocal3D.Count];
            int i = 0;
            foreach (var (bits, transform) in dirtyLocal3D)
            {
                transforms[i] = Transform3D.For(new Entity(bits));
                values[i] = new NodePose3D(
                    new Vector3(transform.Position.X, transform.Position.Y, transform.Position.Z),
                    new Quaternion(
                        transform.Rotation.X,
                        transform.Rotation.Y,
                        transform.Rotation.Z,
                        transform.Rotation.W
                    ),
                    new Vector3(transform.Scale.X, transform.Scale.Y, transform.Scale.Z)
                );
                i++;
            }

            Transform3D.SetLocalPoses(transforms, values);
        }
    }

    private sealed class FrameState
    {
        internal int Depth;
        internal bool PhaseActive;
        internal readonly Dictionary<ulong, FfiTransform2D> Local2D = new();
        internal readonly Dictionary<ulong, FfiTransform2D> World2D = new();
        internal readonly Dictionary<ulong, FfiTransform2D> DirtyLocal2D = new();
        internal readonly Dictionary<ulong, FfiTransform3D> Local3D = new();
        internal readonly Dictionary<ulong, FfiTransform3D> World3D = new();
        internal readonly Dictionary<ulong, FfiTransform3D> DirtyLocal3D = new();
        internal readonly Dictionary<ulong, FfiTransform2D> PhaseDirtyLocal2D = new();
        internal readonly Dictionary<ulong, FfiTransform3D> PhaseDirtyLocal3D = new();
        internal readonly Dictionary<ulong, FfiTransform2D> PhaseLatestLocal2D = new();
        internal readonly Dictionary<ulong, FfiTransform3D> PhaseLatestLocal3D = new();

        internal void ClearCallback()
        {
            Local2D.Clear();
            World2D.Clear();
            DirtyLocal2D.Clear();
            Local3D.Clear();
            World3D.Clear();
            DirtyLocal3D.Clear();
        }
    }

    private static bool Same(FfiTransform2D a, FfiTransform2D b)
    {
        return a.Position.X == b.Position.X
            && a.Position.Y == b.Position.Y
            && a.Rotation == b.Rotation
            && a.Scale.X == b.Scale.X
            && a.Scale.Y == b.Scale.Y;
    }

    private static bool Same(FfiTransform3D a, FfiTransform3D b)
    {
        return a.Position.X == b.Position.X
            && a.Position.Y == b.Position.Y
            && a.Position.Z == b.Position.Z
            && a.Rotation.X == b.Rotation.X
            && a.Rotation.Y == b.Rotation.Y
            && a.Rotation.Z == b.Rotation.Z
            && a.Rotation.W == b.Rotation.W
            && a.Scale.X == b.Scale.X
            && a.Scale.Y == b.Scale.Y
            && a.Scale.Z == b.Scale.Z;
    }
}
