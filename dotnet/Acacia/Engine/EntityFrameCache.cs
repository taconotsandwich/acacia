namespace Acacia.Engine;

internal static class EntityFrameCache
{
    [ThreadStatic]
    private static FrameState? t_state;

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
        if (state.Depth <= 0)
            t_state = null;
    }

    internal static void Discard()
    {
        t_state = null;
    }

    internal static void ResetForPlayExit() => t_state = null;

    internal static bool TryReadAlive(Entity entity, out bool alive)
    {
        var state = t_state;
        if (state != null && state.Alive.TryGetValue(entity.Bits, out alive))
            return true;

        alive = false;
        return false;
    }

    internal static void StoreAlive(Entity entity, bool alive)
    {
        t_state?.Alive.TryAdd(entity.Bits, alive);
    }

    internal static int AliveCountForTests => t_state?.Alive.Count ?? 0;

    private sealed class FrameState
    {
        internal int Depth;
        internal readonly Dictionary<ulong, bool> Alive = new();
    }
}
