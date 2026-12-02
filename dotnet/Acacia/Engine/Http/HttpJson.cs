#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.Loader;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Text.Json.Serialization.Metadata;

namespace Acacia.Engine.Http;

public static class HttpTypeRegistry
{
    private static readonly object s_gate = new();
    private static readonly HttpTypeRegistrationScope s_permanent = new();
    private static readonly ConditionalWeakTable<AssemblyLoadContext, HttpTypeRegistrationScope>
        s_collectibleScopes = new();
    private static WeakReference<AssemblyLoadContext>? s_activeGameplayContext;
    private static int s_version;

    public static void Register(JsonSerializerContext context)
    {
        ArgumentNullException.ThrowIfNull(context);

        lock (s_gate)
        {
            HttpTypeRegistrationScope? active = TryGetActiveGameplayScope(
                out AssemblyLoadContext? activeContext);
            AssemblyLoadContext owner = active is not null
                ? activeContext!
                : AssemblyLoadContext.GetLoadContext(context.GetType().Assembly)
                    ?? AssemblyLoadContext.Default;
            ValidateMetadataAssembly(context.GetType().Assembly, owner, "serializer context");
            HttpTypeRegistrationScope scope = GetRegistrationScope(owner);
            foreach (JsonSerializerContext registered in scope.Contexts)
            {
                if (ReferenceEquals(registered, context))
                    return;
            }

            scope.Contexts.Add(context);
            AdvanceVersion();
        }
    }

    public static void Register<T>(JsonTypeInfo<T> typeInfo)
    {
        ArgumentNullException.ThrowIfNull(typeInfo);

        lock (s_gate)
        {
            HttpTypeRegistrationScope? active = TryGetActiveGameplayScope(
                out AssemblyLoadContext? activeContext);
            AssemblyLoadContext owner = active is not null
                ? activeContext!
                : InferExplicitMetadataOwner(typeInfo) ?? AssemblyLoadContext.Default;
            ValidateExplicitMetadataOwner(typeInfo, owner);
            HttpTypeRegistrationScope scope = GetRegistrationScope(owner);
            scope.Explicit[typeof(T)] = typeInfo;
            AdvanceVersion();
        }
    }

    public static bool TryGet<T>(out JsonTypeInfo<T>? typeInfo)
    {
        lock (s_gate)
        {
            HttpTypeRegistrationScope? active = TryGetActiveGameplayScope(out _);
            HttpTypeRegistrationScope? cache = active;
            if (cache is null)
            {
                AssemblyLoadContext owner = AssemblyLoadContext.GetLoadContext(typeof(T).Assembly)
                    ?? AssemblyLoadContext.Default;
                if (!owner.IsCollectible)
                    cache = s_permanent;
            }

            if (cache is not null
                && cache.Cache.TryGetValue(typeof(T), out HttpTypeCacheEntry cached)
                && cached.Version == s_version)
            {
                typeInfo = cached.TypeInfo as JsonTypeInfo<T>;
                return typeInfo is not null;
            }

            JsonTypeInfo? match = Find(typeof(T), active);
            if (match is not null && match is not JsonTypeInfo<T>)
            {
                throw new InvalidOperationException(
                    $"Registered JSON metadata for {typeof(T).FullName} has an incompatible runtime type.");
            }

            cache?.Cache[typeof(T)] = new HttpTypeCacheEntry(s_version, match);
            typeInfo = match as JsonTypeInfo<T>;
            return typeInfo is not null;
        }
    }

    public static JsonTypeInfo<T> Get<T>()
    {
        if (TryGet<T>(out JsonTypeInfo<T>? typeInfo))
            return typeInfo!;

        throw new InvalidOperationException(
            $"No source-generated JSON metadata is registered for {typeof(T).FullName}. " +
            "Add the type to a JsonSerializerContext and register that context with HttpTypeRegistry.");
    }

    internal static void BeginGameplayScope(AssemblyLoadContext context)
    {
        ArgumentNullException.ThrowIfNull(context);
        if (!context.IsCollectible)
            throw new ArgumentException("The gameplay JSON scope requires a collectible assembly load context.", nameof(context));

        lock (s_gate)
        {
            if (TryGetActiveGameplayScope(out AssemblyLoadContext? active) is not null)
            {
                throw new InvalidOperationException(
                    ReferenceEquals(active, context)
                        ? "The gameplay JSON scope is already active."
                        : "Another gameplay JSON scope is still active.");
            }

            HttpTypeRegistrationScope scope = s_collectibleScopes.GetValue(
                context,
                static _ => new HttpTypeRegistrationScope());
            scope.Clear();
            s_activeGameplayContext = new WeakReference<AssemblyLoadContext>(context);
            AdvanceVersion();
        }
    }

    internal static void EndGameplayScope(AssemblyLoadContext context)
    {
        ArgumentNullException.ThrowIfNull(context);
        lock (s_gate)
        {
            HttpTypeRegistrationScope? active = TryGetActiveGameplayScope(
                out AssemblyLoadContext? activeContext);
            if (active is null || !ReferenceEquals(activeContext, context))
                throw new InvalidOperationException("The specified gameplay JSON scope is not active.");

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
            AcaciaHttp.ReleaseGameplayAssembly(context);
#endif
            active.Clear();
            s_collectibleScopes.Remove(context);
            s_activeGameplayContext = null;
            AdvanceVersion();
        }
    }

    internal static int ActiveGameplayRegistrationCount
    {
        get
        {
            lock (s_gate)
            {
                HttpTypeRegistrationScope? active = TryGetActiveGameplayScope(out _);
                return active is null
                    ? 0
                    : active.Contexts.Count + active.Explicit.Count;
            }
        }
    }

    internal static void WithActiveGameplayOwner(
        Action<AssemblyLoadContext?> operation)
    {
        ArgumentNullException.ThrowIfNull(operation);
        lock (s_gate)
        {
            HttpTypeRegistrationScope? active = TryGetActiveGameplayScope(
                out AssemblyLoadContext? activeContext);
            operation(active is null ? null : activeContext);
        }
    }

    internal static byte[] Serialize<T>(T value, JsonTypeInfo<T>? typeInfo = null)
    {
        return JsonSerializer.SerializeToUtf8Bytes(value, typeInfo ?? Get<T>());
    }

    internal static T? Deserialize<T>(ReadOnlySpan<byte> payload, JsonTypeInfo<T>? typeInfo = null)
    {
        return JsonSerializer.Deserialize(payload, typeInfo ?? Get<T>());
    }

    private static HttpTypeRegistrationScope GetRegistrationScope(AssemblyLoadContext owner)
    {
        if (!owner.IsCollectible)
            return s_permanent;

        HttpTypeRegistrationScope? active = TryGetActiveGameplayScope(
            out AssemblyLoadContext? activeContext);
        if (active is null || !ReferenceEquals(activeContext, owner))
        {
            throw new InvalidOperationException(
                "A collectible JSON context can only register inside the active gameplay scope.");
        }
        return active;
    }

    private static void ValidateExplicitMetadataOwner<T>(
        JsonTypeInfo<T> typeInfo,
        AssemblyLoadContext registrationOwner)
    {
        ValidateMetadataAssembly(typeof(T).Assembly, registrationOwner, "serialized type");
        if (typeInfo.OriginatingResolver is not null)
        {
            ValidateMetadataAssembly(
                typeInfo.OriginatingResolver.GetType().Assembly,
                registrationOwner,
                "originating resolver");
        }
        ValidateMetadataAssembly(
            typeInfo.Converter.GetType().Assembly,
            registrationOwner,
            "converter");
    }

    private static AssemblyLoadContext? InferExplicitMetadataOwner<T>(JsonTypeInfo<T> typeInfo)
    {
        AssemblyLoadContext? owner = CollectibleOwner(typeof(T).Assembly);
        if (typeInfo.OriginatingResolver is not null)
        {
            owner = MergeCollectibleOwner(
                owner,
                CollectibleOwner(typeInfo.OriginatingResolver.GetType().Assembly));
        }
        return MergeCollectibleOwner(
            owner,
            CollectibleOwner(typeInfo.Converter.GetType().Assembly));
    }

    private static AssemblyLoadContext? MergeCollectibleOwner(
        AssemblyLoadContext? current,
        AssemblyLoadContext? candidate)
    {
        if (candidate is null)
            return current;
        if (current is not null && !ReferenceEquals(current, candidate))
        {
            throw new InvalidOperationException(
                "JSON metadata cannot combine types from different collectible assembly scopes.");
        }
        return candidate;
    }

    private static AssemblyLoadContext? CollectibleOwner(Assembly assembly)
    {
        AssemblyLoadContext owner = AssemblyLoadContext.GetLoadContext(assembly)
            ?? AssemblyLoadContext.Default;
        return owner.IsCollectible ? owner : null;
    }

    private static void ValidateMetadataAssembly(
        Assembly assembly,
        AssemblyLoadContext registrationOwner,
        string component)
    {
        AssemblyLoadContext metadataOwner = AssemblyLoadContext.GetLoadContext(assembly)
            ?? AssemblyLoadContext.Default;
        if (metadataOwner.IsCollectible && !ReferenceEquals(metadataOwner, registrationOwner))
        {
            throw new InvalidOperationException(
                $"JSON metadata {component} belongs to a different collectible assembly scope.");
        }
    }

    private static HttpTypeRegistrationScope? TryGetActiveGameplayScope(
        out AssemblyLoadContext? context)
    {
        context = null;
        if (s_activeGameplayContext is null
            || !s_activeGameplayContext.TryGetTarget(out AssemblyLoadContext? active))
        {
            return null;
        }

        context = active;
        return s_collectibleScopes.TryGetValue(active, out HttpTypeRegistrationScope? scope)
            ? scope
            : null;
    }

    private static JsonTypeInfo? Find(Type type, HttpTypeRegistrationScope? active)
    {
        if (active is not null
            && active.Explicit.TryGetValue(type, out JsonTypeInfo? activeExplicit))
        {
            return activeExplicit;
        }
        if (s_permanent.Explicit.TryGetValue(type, out JsonTypeInfo? permanentExplicit))
            return permanentExplicit;

        JsonTypeInfo? match = null;
        if (active is not null)
            match = FindInScope(type, active);

        JsonTypeInfo? permanent = FindInScope(type, s_permanent);
        if (match is not null && permanent is not null && !ReferenceEquals(match, permanent))
            ThrowAmbiguous(type);
        return match ?? permanent;
    }

    private static JsonTypeInfo? FindInScope(Type type, HttpTypeRegistrationScope scope)
    {
        JsonTypeInfo? match = null;
        foreach (JsonSerializerContext context in scope.Contexts)
        {
            JsonTypeInfo? candidate = context.GetTypeInfo(type);
            if (candidate is null)
                continue;
            if (match is not null && !ReferenceEquals(match, candidate))
                ThrowAmbiguous(type);
            match = candidate;
        }
        return match;
    }

    private static void ThrowAmbiguous(Type type)
    {
        throw new InvalidOperationException(
            $"Multiple generated JSON contexts contain {type.FullName}. " +
            $"Register the intended JsonTypeInfo<{type.Name}> explicitly.");
    }

    private static void AdvanceVersion()
    {
        checked
        {
            s_version++;
        }
    }

    private sealed class HttpTypeRegistrationScope
    {
        internal List<JsonSerializerContext> Contexts { get; } = new();
        internal Dictionary<Type, JsonTypeInfo> Explicit { get; } = new();
        internal Dictionary<Type, HttpTypeCacheEntry> Cache { get; } = new();

        internal void Clear()
        {
            Contexts.Clear();
            Explicit.Clear();
            Cache.Clear();
        }
    }

    private readonly record struct HttpTypeCacheEntry(int Version, JsonTypeInfo? TypeInfo);
}
#endif
