namespace Acacia.Engine;

internal static class NativeComponentCache
{
    private static readonly object Gate = new();
    private static readonly Dictionary<ulong, Dictionary<ManagedComponentKind, Component>> ComponentsByEntity = new();

    internal static Component? GetOrCreate(
        Entity entity,
        ManagedComponentKind kind,
        Func<Component?> create)
    {
        EnumGuards.ThrowIfUndefined(kind, nameof(kind));
        ArgumentNullException.ThrowIfNull(create);
        if (entity.Bits == 0)
            return null;

        lock (Gate)
        {
            if (ComponentsByEntity.TryGetValue(entity.Bits, out var entityComponents) &&
                entityComponents.TryGetValue(kind, out var existing))
                return existing;

            var component = create();
            if (component == null)
                return null;

            if (!ComponentsByEntity.TryGetValue(entity.Bits, out entityComponents))
            {
                entityComponents = new Dictionary<ManagedComponentKind, Component>();
                ComponentsByEntity.Add(entity.Bits, entityComponents);
            }
            entityComponents[kind] = component;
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
            if (!ComponentsByEntity.TryGetValue(entity.Bits, out var entityComponents))
                return;

            entityComponents.Remove(kind);
            if (entityComponents.Count == 0)
                ComponentsByEntity.Remove(entity.Bits);
        }
    }

    internal static void RemoveEntity(Entity entity)
    {
        if (entity.Bits == 0)
            return;

        lock (Gate)
        {
            ComponentsByEntity.Remove(entity.Bits);
        }
    }

    internal static (int EntityCount, int ComponentCount) CountsForTests()
    {
        lock (Gate)
        {
            return (
                ComponentsByEntity.Count,
                ComponentsByEntity.Values.Sum(components => components.Count));
        }
    }

    internal static void ResetForPlayExit()
    {
        lock (Gate)
        {
            ComponentsByEntity.Clear();
        }
    }

    internal static void ClearForTests() => ResetForPlayExit();
}
