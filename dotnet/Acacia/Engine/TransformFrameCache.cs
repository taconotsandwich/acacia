using System.Numerics;

namespace Acacia.Engine;

internal static class TransformFrameCache
{
    [ThreadStatic]
    private static FrameState? t_state;
    [ThreadStatic]
    internal static Exception? EndFailureForTests;

    internal static bool IsActive => t_state is { Depth: > 0 };

    internal static void Begin()
    {
        var state = t_state;
        if (state == null)
        {
            t_state = new FrameState { Depth = 1 };
            return;
        }

        state.Depth++;
    }

    internal static void End()
    {
        var state = t_state;
        if (state == null)
            return;

        state.Depth--;
        if (state.Depth > 0)
            return;

        try
        {
            Exception? testFailure = EndFailureForTests;
            EndFailureForTests = null;
            Flush(state);
            if (testFailure is not null)
                throw testFailure;
        }
        finally
        {
            t_state = null;
        }
    }

    internal static void Discard()
    {
        t_state = null;
    }

    internal static bool TryReadLocal2D(Entity entity, out FfiTransform2D transform)
    {
        var state = t_state;
        if (state != null)
        {
            ulong key = entity.Bits;
            if (state.DirtyLocal2D.TryGetValue(key, out transform))
                return true;
            if (state.Local2D.TryGetValue(key, out transform))
                return true;
        }

        transform = default;
        return false;
    }

    internal static void StoreLocal2D(Entity entity, FfiTransform2D transform)
    {
        t_state?.Local2D.TryAdd(entity.Bits, transform);
    }

    internal static bool TryQueueLocal2D(Entity entity, FfiTransform2D transform)
    {
        var state = t_state;
        if (state == null)
            return false;

        ulong key = entity.Bits;
        if (state.DirtyLocal2D.TryGetValue(key, out var dirty) && Same(dirty, transform))
            return true;
        if (state.Local2D.TryGetValue(key, out var current) && Same(current, transform))
            return true;

        state.DirtyLocal2D[key] = transform;
        state.Local2D[key] = transform;
        state.World2D.Remove(key);
        return true;
    }

    internal static bool TryReadWorld2D(Entity entity, out FfiTransform2D transform)
    {
        var state = t_state;
        if (state != null && state.World2D.TryGetValue(entity.Bits, out transform))
            return true;

        transform = default;
        return false;
    }

    internal static void StoreWorld2D(Entity entity, FfiTransform2D transform)
    {
        t_state?.World2D.TryAdd(entity.Bits, transform);
    }

    internal static bool TryReadLocal3D(Entity entity, out FfiTransform3D transform)
    {
        var state = t_state;
        if (state != null)
        {
            ulong key = entity.Bits;
            if (state.DirtyLocal3D.TryGetValue(key, out transform))
                return true;
            if (state.Local3D.TryGetValue(key, out transform))
                return true;
        }

        transform = default;
        return false;
    }

    internal static void StoreLocal3D(Entity entity, FfiTransform3D transform)
    {
        t_state?.Local3D.TryAdd(entity.Bits, transform);
    }

    internal static bool TryQueueLocal3D(Entity entity, FfiTransform3D transform)
    {
        var state = t_state;
        if (state == null)
            return false;

        ulong key = entity.Bits;
        if (state.DirtyLocal3D.TryGetValue(key, out var dirty) && Same(dirty, transform))
            return true;
        if (state.Local3D.TryGetValue(key, out var current) && Same(current, transform))
            return true;

        state.DirtyLocal3D[key] = transform;
        state.Local3D[key] = transform;
        state.World3D.Remove(key);
        return true;
    }

    internal static bool TryReadWorld3D(Entity entity, out FfiTransform3D transform)
    {
        var state = t_state;
        if (state != null && state.World3D.TryGetValue(entity.Bits, out transform))
            return true;

        transform = default;
        return false;
    }

    internal static void StoreWorld3D(Entity entity, FfiTransform3D transform)
    {
        t_state?.World3D.TryAdd(entity.Bits, transform);
    }

    internal static int PendingLocal2DWriteCountForTests => t_state?.DirtyLocal2D.Count ?? 0;

    internal static int PendingLocal3DWriteCountForTests => t_state?.DirtyLocal3D.Count ?? 0;

    private static void Flush(FrameState state)
    {
        if (state.DirtyLocal2D.Count > 0)
        {
            var transforms = new Transform2D[state.DirtyLocal2D.Count];
            var values = new (Vector2 Position, float Rotation, Vector2 Scale)[state.DirtyLocal2D.Count];
            int i = 0;
            foreach (var (bits, transform) in state.DirtyLocal2D)
            {
                transforms[i] = Transform2D.For(new Entity { Bits = bits });
                values[i] = (
                    new Vector2(transform.Position.X, transform.Position.Y),
                    transform.Rotation,
                    new Vector2(transform.Scale.X, transform.Scale.Y));
                i++;
            }

            Transform2D.SetLocalTransforms(transforms, values);
        }

        if (state.DirtyLocal3D.Count > 0)
        {
            var transforms = new Transform3D[state.DirtyLocal3D.Count];
            var values = new NodePose[state.DirtyLocal3D.Count];
            int i = 0;
            foreach (var (bits, transform) in state.DirtyLocal3D)
            {
                transforms[i] = Transform3D.For(new Entity { Bits = bits });
                values[i] = new NodePose(
                    new Vector3(transform.Position.X, transform.Position.Y, transform.Position.Z),
                    new Quaternion(transform.Rotation.X, transform.Rotation.Y, transform.Rotation.Z, transform.Rotation.W),
                    new Vector3(transform.Scale.X, transform.Scale.Y, transform.Scale.Z));
                i++;
            }

            Transform3D.SetLocalPoses(transforms, values);
        }
    }

    private sealed class FrameState
    {
        internal int Depth;
        internal readonly Dictionary<ulong, FfiTransform2D> Local2D = new();
        internal readonly Dictionary<ulong, FfiTransform2D> World2D = new();
        internal readonly Dictionary<ulong, FfiTransform2D> DirtyLocal2D = new();
        internal readonly Dictionary<ulong, FfiTransform3D> Local3D = new();
        internal readonly Dictionary<ulong, FfiTransform3D> World3D = new();
        internal readonly Dictionary<ulong, FfiTransform3D> DirtyLocal3D = new();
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
