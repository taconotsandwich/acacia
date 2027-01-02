using Acacia.Engine.CompilerServices;

namespace Acacia.Engine;

/// <summary>
/// Resolves the managed script instances attached to an entity by reading their
/// GC handles straight out of the native ManagedScriptStore.
///
/// This replaces the old <c>ManagedComponentStore</c> weak-reference map. The
/// authoritative binding between an entity and a script instance is the
/// <c>gc_handle</c> stored in the ManagedScriptStore entry keyed by entity and
/// script type, which native dispatch, teardown, and field access already read.
/// Looking a script up here therefore hits the exact same handle the engine
/// itself dispatches to — a script is findable the instant its store entry exists
/// (i.e. immediately after attach), and it disappears the instant the entry is
/// removed (detach/despawn), with no second managed table that could drift out of
/// sync or hold a stale/hot-reloaded instance alive.
///
/// Ordering and violation semantics:
/// <list type="bullet">
/// <item>Results are in dispatch order — <c>(execution_order, registration
/// index)</c> — so plural lookups observe scripts in the order they run. Each
/// registered script type contributes at most one instance per entity because
/// that pair is a unique ManagedScriptStore key, so an "exact type" match is
/// unique.</item>
/// <item>The <c>GetComponent</c>/<c>TryGet</c> contract is preserved: absent,
/// dead-entity, and off-thread lookups return <c>null</c>/<c>false</c> rather
/// than throwing. Off the engine's script thread there is no bound world, so no
/// scripts are findable and the lookup reports empty; a script that is
/// <em>found</em> and then touches engine state still fails fast through the
/// normal engine-access guards.</item>
/// </list>
/// </summary>
internal static class ScriptLookup
{
    /// <summary>
    /// Every live script instance on <paramref name="entity"/>, in dispatch
    /// order. Empty when the entity is dead/absent, has no scripts, or the call
    /// happens off the script thread (no world bound).
    /// </summary>
    internal static AcaciaScript[] GetScripts(Entity entity)
    {
        if (entity.Bits == 0)
            return Array.Empty<AcaciaScript>();

        var handles = CollectHandles(entity);
        if (handles.Length == 0)
            return Array.Empty<AcaciaScript>();

        var scripts = new List<AcaciaScript>(handles.Length);
        foreach (var handle in handles)
        {
            // A handle read from a live store entry always resolves: the managed GC
            // handle is freed inside the same single-threaded teardown that
            // removes the entry, so entry presence implies a live target. The null
            // guard is belt-and-suspenders.
            var script = MarshalHelper.GetBehaviour(handle);
            if (script != null)
                scripts.Add(script);
        }

        return scripts.Count == 0 ? Array.Empty<AcaciaScript>() : scripts.ToArray();
    }

    /// <summary>
    /// Try to resolve a script of type <typeparamref name="T"/> on
    /// <paramref name="entity"/>, preferring an exact script-type match and
    /// otherwise the first assignable script in dispatch order.
    /// </summary>
    internal static bool TryGet<T>(Entity entity, out T? component)
        where T : Component
    {
        component = null;
        if (entity.Bits == 0)
            return false;

        return SelectMatch(GetScripts(entity), out component);
    }

    /// <summary>
    /// Pure selection over an already-resolved script list: an exact
    /// registered-script-type-id match wins (unique per entity); failing that,
    /// the first script assignable to <typeparamref name="T"/> in dispatch order
    /// is returned. Extracted so the match policy is unit-testable without a
    /// native world.
    /// </summary>
    internal static bool SelectMatch<T>(IReadOnlyList<AcaciaScript> scripts, out T? component)
        where T : Component
    {
        component = null;

        var hasRequestedScriptTypeId = ScriptRuntime.TryGetRegisteredScriptTypeId<T>(out var requestedScriptTypeId);

        T? assignable = null;
        for (int i = 0; i < scripts.Count; i++)
        {
            var existing = scripts[i];

            if (
                hasRequestedScriptTypeId
                && ScriptRuntime.TryGetScriptTypeId(existing, out var existingScriptTypeId)
                && existingScriptTypeId == requestedScriptTypeId
            )
            {
                component = (T)(Component)existing;
                return true;
            }

            if (assignable == null && existing is T typed)
                assignable = typed;
        }

        if (assignable != null)
        {
            component = assignable;
            return true;
        }

        return false;
    }

    /// <summary>
    /// Two-call native round-trip: read the script count, then fill a buffer of
    /// GC handles. Returns an empty array on any non-Ok status (dead entity, or
    /// no world bound on the current thread).
    /// </summary>
    private static unsafe ulong[] CollectHandles(Entity entity)
    {
        int count = 0;
        var status = NativeMethods.acacia_script_collect_handles(entity, IntPtr.Zero, 0, (IntPtr)(&count));
        if (status != StatusCode.Ok || count <= 0)
            return Array.Empty<ulong>();

        var handles = new ulong[count];
        int filled = 0;
        fixed (ulong* ptr = handles)
        {
            status = NativeMethods.acacia_script_collect_handles(
                entity,
                (IntPtr)ptr,
                handles.Length,
                (IntPtr)(&filled)
            );
        }

        if (status != StatusCode.Ok)
            return Array.Empty<ulong>();

        // On the single script thread nothing mutates storage between the two
        // synchronous calls, so `filled == count`. Trim defensively in case the
        // count ever shrinks under us.
        if (filled < handles.Length)
        {
            if (filled <= 0)
                return Array.Empty<ulong>();
            Array.Resize(ref handles, filled);
        }

        return handles;
    }
}
