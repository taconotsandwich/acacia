namespace Acacia.Engine;

internal static class ManagedComponentStore
{
    private static readonly object Gate = new();
    private static readonly Dictionary<ulong, List<WeakReference<AcaciaScript>>> ComponentsByEntity = new();

    internal static void Track(AcaciaScript component)
    {
        ulong bits = component.Entity.Inner.Bits;
        if (bits == 0)
            return;

        lock (Gate)
        {
            if (!ComponentsByEntity.TryGetValue(bits, out var components))
            {
                components = new List<WeakReference<AcaciaScript>>();
                ComponentsByEntity[bits] = components;
            }

            for (int i = components.Count - 1; i >= 0; i--)
            {
                if (!components[i].TryGetTarget(out var existing))
                {
                    components.RemoveAt(i);
                    continue;
                }

                if (ReferenceEquals(existing, component))
                    return;
            }

            components.Add(new WeakReference<AcaciaScript>(component));
        }
    }

    internal static void Untrack(AcaciaScript component)
    {
        ulong bits = component.Entity.Inner.Bits;
        if (bits == 0)
            return;

        lock (Gate)
        {
            if (!ComponentsByEntity.TryGetValue(bits, out var components))
                return;

            for (int i = components.Count - 1; i >= 0; i--)
            {
                if (!components[i].TryGetTarget(out var existing) || ReferenceEquals(existing, component))
                    components.RemoveAt(i);
            }

            if (components.Count == 0)
                ComponentsByEntity.Remove(bits);
        }
    }

    internal static bool TryGet<T>(Entity entity, out T? component) where T : Component
    {
        component = null;
        if (entity.Bits == 0)
            return false;

        lock (Gate)
        {
            if (!ComponentsByEntity.TryGetValue(entity.Bits, out var components))
                return false;

            var hasRequestedScriptTypeId = ScriptRuntime.TryGetRegisteredScriptTypeId<T>(
                out var requestedScriptTypeId);
            T? assignable = null;
            for (int i = components.Count - 1; i >= 0; i--)
            {
                if (!components[i].TryGetTarget(out var existing))
                {
                    components.RemoveAt(i);
                    continue;
                }

                if (hasRequestedScriptTypeId &&
                    ScriptRuntime.TryGetScriptTypeId(existing, out var existingScriptTypeId) &&
                    existingScriptTypeId == requestedScriptTypeId)
                {
                    component = (T)(Component)existing;
                    return true;
                }

                if (assignable == null && existing is T typed)
                    assignable = typed;
            }

            if (components.Count == 0)
                ComponentsByEntity.Remove(entity.Bits);

            if (assignable != null)
            {
                component = assignable;
                return true;
            }

            return false;
        }
    }

    internal static AcaciaScript[] GetScripts(Entity entity)
    {
        if (entity.Bits == 0)
            return Array.Empty<AcaciaScript>();

        lock (Gate)
        {
            if (!ComponentsByEntity.TryGetValue(entity.Bits, out var components))
                return Array.Empty<AcaciaScript>();

            var scripts = new List<AcaciaScript>(components.Count);
            for (int i = components.Count - 1; i >= 0; i--)
            {
                if (!components[i].TryGetTarget(out var existing))
                {
                    components.RemoveAt(i);
                    continue;
                }

                scripts.Add(existing);
            }

            if (components.Count == 0)
                ComponentsByEntity.Remove(entity.Bits);

            return scripts.ToArray();
        }
    }

    internal static void ClearForTests()
    {
        lock (Gate)
        {
            ComponentsByEntity.Clear();
        }
    }
}
