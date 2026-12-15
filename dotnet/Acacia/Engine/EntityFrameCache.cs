namespace Acacia.Engine;

internal static class EntityFrameCache
{
    [ThreadStatic]
    private static FrameState? _state;

    internal static void Begin()
    {
        var state = _state;
        if (state == null)
        {
            _state = new FrameState { Depth = 1 };
            return;
        }

        state.Depth++;
    }

    internal static void End()
    {
        var state = _state;
        if (state == null)
            return;

        state.Depth--;
        if (state.Depth <= 0)
            _state = null;
    }

    internal static void Discard()
    {
        _state = null;
    }

    internal static void ResetForPlayExit() => _state = null;

    internal static bool TryReadAlive(Entity entity, out bool alive)
    {
        var state = _state;
        if (state != null && state.Alive.TryGetValue(entity.Bits, out alive))
            return true;

        alive = false;
        return false;
    }

    internal static void StoreAlive(Entity entity, bool alive)
    {
        _state?.Alive.TryAdd(entity.Bits, alive);
    }

    internal static int AliveCountForTests => _state?.Alive.Count ?? 0;

    private sealed class FrameState
    {
        internal int Depth;
        internal readonly Dictionary<ulong, bool> Alive = new();
    }
}
