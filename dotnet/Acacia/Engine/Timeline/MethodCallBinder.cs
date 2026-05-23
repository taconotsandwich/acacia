using System.Collections.Concurrent;
using System.Reflection;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Built-in binder for <see cref="TimelineMethodCallClip"/>. When the playback head reaches a
/// method-call clip, the binder looks up a <see cref="Component"/> subtype by simple name on
/// the resolved entity and invokes a parameterless <c>void</c> method on it.
/// </summary>
/// <remarks>
/// <para>
/// Spec: the design notes section 4.3. Look-up results are cached per
/// <c>(componentTypeName, methodName)</c> so repeated dispatches do not re-scan loaded
/// assemblies. A failed lookup (missing component type, missing method, non-void return,
/// or required parameters) caches as "no match" so repeated misses are equally cheap; the
/// validator surfaces these as build-time diagnostics in the validator commit.
/// </para>
/// <para>
/// Hand-written rather than generated because the body has no per-track variability and
/// benefits from full C# tooling (xmldoc, reflection cache, exception types).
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

    /// <summary>Test helper: clear the look-up cache. Production code should not call this.</summary>
    internal static void ResetCacheForTests() => Cache.Clear();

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
        if (entity.Inner.Bits == 0) return;
        if (clip is not TimelineMethodCallClip methodCall) return;

        var lookup = Cache.GetOrAdd(
            (methodCall.ComponentTypeName, methodCall.MethodName),
            static key => ResolveLookup(key.ComponentType, key.Method));

        if (!lookup.IsResolvable) return;

        var node = new Node(entity.Inner);
        var component = TryGetComponent(node, lookup.ComponentType!);
        if (component is null) return;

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
        var componentType = FindComponentTypeBySimpleName(componentTypeName);
        if (componentType is null) return new MethodLookup(null, null);

        var method = componentType.GetMethod(
            methodName,
            BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic,
            binder: null,
            types: Type.EmptyTypes,
            modifiers: null);

        // Reject anything that isn't a real parameterless void method; the runtime is forgiving
        // but the validator should flag these at build time.
        if (method is null || method.ReturnType != typeof(void) || method.GetParameters().Length != 0)
            return new MethodLookup(componentType, null);

        return new MethodLookup(componentType, method);
    }

    private static Type? FindComponentTypeBySimpleName(string name)
    {
        foreach (var assembly in AppDomain.CurrentDomain.GetAssemblies())
        {
            Type[] types;
            try { types = assembly.GetTypes(); }
            catch (ReflectionTypeLoadException ex)
            {
                types = ex.Types.Where(t => t is not null).Cast<Type>().ToArray();
            }
            foreach (var t in types)
            {
                if (t.Name == name && typeof(Component).IsAssignableFrom(t) && !t.IsAbstract)
                    return t;
            }
        }
        return null;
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
