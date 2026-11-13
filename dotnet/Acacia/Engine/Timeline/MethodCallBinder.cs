using System.Collections.Concurrent;
using System.Reflection;
using System.Runtime.CompilerServices;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Built-in binder for <see cref="TimelineMethodCallClip"/>. When the playback head reaches a
/// method-call clip, the binder looks up a <see cref="Component"/> subtype by name (simple or
/// fully qualified) on the resolved entity and invokes a parameterless <c>void</c> method on it.
/// </summary>
/// <remarks>
/// <para>
/// Spec: the design notes section 4.3. Type lookup is backed by an index built once at
/// module load (via <c>[ModuleInitializer]</c>) that walks every loaded assembly and records
/// every concrete <see cref="Component"/> subtype keyed by both <c>Type.Name</c> and
/// <c>Type.FullName</c>. Cold-call latency for a fresh method-call clip is therefore a couple
/// of dictionary probes, not an O(N-types) assembly scan.
/// </para>
/// <para>
/// Ambiguity handling: when the same simple name appears in more than one assembly, the index
/// stores the colliding names with no associated type. A lookup by that simple name returns
/// null; callers should use the fully qualified name instead. The first-write-wins behavior
/// of the previous implementation silently picked an arbitrary winner; this version surfaces
/// the problem.
/// </para>
/// <para>
/// New assemblies loaded after startup (plugins, dynamically generated code) trigger
/// <see cref="AppDomain.AssemblyLoad"/>; the index incorporates their <see cref="Component"/>
/// subtypes lazily on first dispatch after the load.
/// </para>
/// </remarks>
public sealed class MethodCallBinder : ITrackBinder
{
    private static readonly ConcurrentDictionary<(string ComponentType, string Method), MethodLookup> Cache
        = new();

    private readonly record struct MethodLookup(Type? ComponentType, MethodInfo? Method)
    {
        public bool IsResolvable => ComponentType is not null && Method is not null;
    }

    // ---------------------------------------------------------------------
    // Component-type index, built once at module load.
    // ---------------------------------------------------------------------

    /// <summary>Type at this name, or null when the name is ambiguous across multiple assemblies.</summary>
    private static readonly ConcurrentDictionary<string, Type?> NameIndex
        = new(StringComparer.Ordinal);

    private static readonly object IndexGate = new();
    private static readonly ConcurrentQueue<WeakReference<Assembly>> PendingAssemblies = new();
    private static int _indexedAssemblyCount;

#pragma warning disable CA2255   // ModuleInitializer is the right tool: the engine assembly
                                 // owns its own loading semantics and this initializer is the
                                 // documented pattern for "warm up the Component-type index
                                 // once when the assembly loads."
    [ModuleInitializer]
    internal static void BuildIndex()
    {
        // The handler runs inside the runtime's assembly load, so it only queues: taking
        // IndexGate or loading types there deadlocks against a thread that holds the gate
        // while its own type load waits on this assembly. The queue holds the assembly
        // weakly so a collectible context still unloads before any dispatch indexes it.
        AppDomain.CurrentDomain.AssemblyLoad += (_, args) =>
            PendingAssemblies.Enqueue(new WeakReference<Assembly>(args.LoadedAssembly));
        foreach (var asm in AppDomain.CurrentDomain.GetAssemblies())
            IndexAssembly(asm);
    }

    private static void IndexPendingAssemblies()
    {
        if (PendingAssemblies.IsEmpty) return;
        lock (IndexGate)
        {
            while (PendingAssemblies.TryDequeue(out var pending))
            {
                if (pending.TryGetTarget(out var asm))
                    IndexAssembly(asm);
            }
        }
    }

    private static void IndexAssembly(Assembly asm)
    {
        lock (IndexGate)
        {
            Type[] types;
            try { types = asm.GetTypes(); }
            catch (ReflectionTypeLoadException ex)
            {
                types = ex.Types.Where(static t => t is not null).Cast<Type>().ToArray();
            }
            catch
            {
                // Defensive: dynamic assemblies sometimes refuse GetTypes. Skipping them is fine;
                // they cannot host hand-authored game components anyway.
                return;
            }

            foreach (var t in types)
            {
                if (t.IsAbstract) continue;
                if (!typeof(Component).IsAssignableFrom(t)) continue;

                // Index by short name; collisions store null so callers know to use the FQN.
                NameIndex.AddOrUpdate(
                    t.Name,
                    addValue: t,
                    updateValueFactory: (_, existing) => ReferenceEquals(existing, t) ? existing : null);

                // Index by full name (always unambiguous in well-formed builds; collisions still
                // collapse to null defensively).
                if (t.FullName is { Length: > 0 } fqn)
                {
                    NameIndex.AddOrUpdate(
                        fqn,
                        addValue: t,
                        updateValueFactory: (_, existing) => ReferenceEquals(existing, t) ? existing : null);
                }
            }
            Interlocked.Increment(ref _indexedAssemblyCount);
        }
    }
#pragma warning restore CA2255

    /// <summary>Test helper: clear the look-up cache. Production code should not call this.</summary>
    internal static void ResetCacheForTests() => Cache.Clear();

    /// <summary>Test helper: rebuild the type index from the currently loaded assemblies.</summary>
    internal static void RebuildIndexForTests()
    {
        lock (IndexGate)
        {
            PendingAssemblies.Clear();
            NameIndex.Clear();
            foreach (var asm in AppDomain.CurrentDomain.GetAssemblies())
                IndexAssembly(asm);
        }
    }

    internal static void ResetForPlayExit()
    {
        lock (IndexGate)
        {
            Cache.Clear();
            PendingAssemblies.Clear();
            NameIndex.Clear();
            Interlocked.Exchange(ref _indexedAssemblyCount, 0);

            foreach (Assembly asm in AppDomain.CurrentDomain.GetAssemblies())
            {
                if (!asm.IsCollectible)
                    IndexAssembly(asm);
            }
        }
    }

    internal static bool IsTypeIndexedForTests(Type type) =>
        NameIndex.Values.Any(indexed => ReferenceEquals(indexed, type));

    /// <summary>Test helper: count of indexed assemblies. Surface for sanity checks.</summary>
    internal static int IndexedAssemblyCount => _indexedAssemblyCount;

    internal static object IndexGateForTests => IndexGate;

    // ---------------------------------------------------------------------
    // ITrackBinder
    // ---------------------------------------------------------------------

    /// <inheritdoc/>
    public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime)
    {
        // Method-call tracks dispatch only at clip enter; per-frame Evaluate is intentionally a
        // no-op so the player's fired-set bookkeeping is the single source of truth for
        // exactly-once semantics.
    }

    /// <inheritdoc/>
    public void OnClipEnter(EntityRef entity, TimelineClip clip)
    {
        if (clip is not TimelineMethodCallClip methodCall)
            throw new ArgumentException(
                "MethodCallBinder requires a TimelineMethodCallClip.",
                nameof(clip));

        var lookup = Cache.GetOrAdd(
            (methodCall.ComponentTypeName, methodCall.MethodName),
            static key => ResolveLookup(key.ComponentType, key.Method));

        if (!lookup.IsResolvable)
            throw new InvalidOperationException(
                $"Timeline method call target '{methodCall.ComponentTypeName}.{methodCall.MethodName}' is not resolvable.");
        if (entity.Inner.Bits == 0)
            throw new InvalidOperationException("Timeline method call target is empty.");

        var node = new Node(entity.Inner);
        var component = TryGetComponent(node, lookup.ComponentType!);
        if (component is null)
            throw new InvalidOperationException(
                $"Timeline method call target does not have a '{lookup.ComponentType!.FullName}' component.");

        try
        {
            lookup.Method!.Invoke(component, parameters: null);
        }
        catch (TargetInvocationException tie) when (tie.InnerException is not null)
        {
            // Surface the actual game-code exception rather than the reflection wrapper.
            throw tie.InnerException;
        }
    }

    private static MethodLookup ResolveLookup(string componentTypeName, string methodName)
    {
        IndexPendingAssemblies();
        var componentType = NameIndex.TryGetValue(componentTypeName, out var indexed) ? indexed : null;
        if (componentType is null) return new MethodLookup(null, null);

        var method = componentType.GetMethod(
            methodName,
            BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic,
            binder: null,
            types: Type.EmptyTypes,
            modifiers: null);

        // Reject anything that isn't a real parameterless void method; the validator should
        // flag these at build time.
        if (method is null || method.ReturnType != typeof(void) || method.GetParameters().Length != 0)
            return new MethodLookup(componentType, null);

        return new MethodLookup(componentType, method);
    }

    private static Component? TryGetComponent(Node node, Type componentType)
    {
        // Node.Get<T> is generic over T : Component; reach it via MakeGenericMethod so we can
        // dispatch by runtime Type.
        var nodeGet = typeof(Node).GetMethods(BindingFlags.Instance | BindingFlags.Public)
            .FirstOrDefault(m => m.Name == nameof(Node.Get) && m.IsGenericMethodDefinition && m.GetParameters().Length == 0);
        if (nodeGet is null) return null;
        var closed = nodeGet.MakeGenericMethod(componentType);
        return closed.Invoke(node, parameters: null) as Component;
    }
}
