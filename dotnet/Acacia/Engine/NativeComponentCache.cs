namespace Acacia.Engine;

internal readonly record struct NativeComponentCacheKey(ulong EntityBits, ManagedComponentKind Kind);

internal static class NativeComponentCache
{
    private static readonly object Gate = new();
    private static readonly Dictionary<NativeComponentCacheKey, Component> Components = new();

    internal static Component? GetOrCreate(
        Entity entity,
        ManagedComponentKind kind,
        Func<Component?> create)
    {
        EnumGuards.ThrowIfUndefined(kind, nameof(kind));
        ArgumentNullException.ThrowIfNull(create);
        if (entity.Bits == 0)
            return null;

        var key = new NativeComponentCacheKey(entity.Bits, kind);
        lock (Gate)
        {
            if (Components.TryGetValue(key, out var existing) &&
                existing.Entity.Inner.Bits == entity.Bits)
                return existing;

            var component = create();
            if (component == null)
                return null;

            Components[key] = component;
            return component;
        }
    }

    internal static void Remove(Entity entity, ManagedComponentKind kind)
    {
        EnumGuards.ThrowIfUndefined(kind, nameof(kind));
        if (entity.Bits == 0)
            return;

        lock (Gate)
        {
            Components.Remove(new NativeComponentCacheKey(entity.Bits, kind));
        }
    }

    internal static void RemoveEntity(Entity entity)
    {
        if (entity.Bits == 0)
            return;

        lock (Gate)
        {
            foreach (var key in Components.Keys.Where(key => key.EntityBits == entity.Bits).ToArray())
                Components.Remove(key);
        }
    }

    internal static void ClearForTests()
    {
        lock (Gate)
        {
            Components.Clear();
        }
    }
}
