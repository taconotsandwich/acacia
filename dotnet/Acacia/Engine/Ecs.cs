using System.Collections.Concurrent;

namespace Acacia.Engine;

/// <summary>Internal ECS bridge for raw data and archetype queries.</summary>
internal static class Ecs
{
    private static class ComponentTypeSlot<T> where T : unmanaged
    {
        internal static bool Registered;
        internal static ComponentTypeId TypeId;
    }

    /// <summary>Reverse lookup of registered ids keyed by <see cref="Type"/>.</summary>
    private static readonly ConcurrentDictionary<Type, UIntPtr> TypeIdByType = new();

    /// <summary>Register the Rust-side component type id for a C# raw data struct type.</summary>
    internal static void RegisterComponentTypeId<T>(UIntPtr nativeTypeId) where T : unmanaged
    {
        ComponentTypeSlot<T>.Registered = true;
        ComponentTypeSlot<T>.TypeId = new ComponentTypeId { Id = nativeTypeId };
        TypeIdByType[typeof(T)] = nativeTypeId;
    }

    /// <summary>
    /// Resolve the raw component type id for <paramref name="type"/> as a
    /// 32-bit value suitable for the tween FFI. Returns 0 when the type has
    /// not been registered; callers (TweenBinding) treat 0 as a sentinel that
    /// the runtime FFI rejects with <c>ComponentNotFound</c>.
    /// </summary>
    internal static uint GetComponentTypeIdRaw(Type type)
    {
        if (TypeIdByType.TryGetValue(type, out UIntPtr id))
            return (uint)id.ToUInt64();
        return 0;
    }

    internal static void ResetForPlayExit()
    {
        foreach (Type type in TypeIdByType.Keys)
        {
            if (type.Assembly.IsCollectible)
                TypeIdByType.TryRemove(type, out _);
        }
    }

    /// <summary>Return whether the entity has raw ECS data of type <typeparamref name="T"/>.</summary>
    internal static bool HasData<T>(EntityRef entity) where T : unmanaged
    {
        if (!entity.IsAlive)
            throw new InvalidEntityException((uint)(entity.Inner.Bits & 0xFFFFFFFF));

        var typeId = ResolveTypeId<T>();
        return NativeMethods.acacia_entity_has_component(entity.Inner, typeId) != 0;
    }

    /// <summary>Try to read raw ECS data of type <typeparamref name="T"/> from the entity.</summary>
    internal static unsafe bool TryReadData<T>(EntityRef entity, out T value) where T : unmanaged
    {
        if (!entity.IsAlive)
            throw new InvalidEntityException((uint)(entity.Inner.Bits & 0xFFFFFFFF));

        var typeId = ResolveTypeId<T>();
        T read;
        var status = NativeMethods.acacia_entity_get_component(
            entity.Inner,
            typeId,
            (IntPtr)(&read),
            (uint)sizeof(T));

        if (status == StatusCode.Ok)
        {
            value = read;
            return true;
        }

        if (status == StatusCode.ComponentNotFound)
        {
            value = default;
            return false;
        }

        throw new InvalidOperationException($"TryReadData failed with status {status}.");
    }

    /// <summary>Read raw ECS data of type <typeparamref name="T"/> from the entity.</summary>
    internal static unsafe T ReadData<T>(EntityRef entity) where T : unmanaged
    {
        if (!entity.IsAlive)
            throw new InvalidEntityException((uint)(entity.Inner.Bits & 0xFFFFFFFF));

        var typeId = ResolveTypeId<T>();
        T value;
        var status = NativeMethods.acacia_entity_get_component(
            entity.Inner,
            typeId,
            (IntPtr)(&value),
            (uint)sizeof(T));

        if (status != StatusCode.Ok)
            throw new InvalidOperationException($"ReadData failed with status {status}.");

        return value;
    }

    /// <summary>Write raw ECS data of type <typeparamref name="T"/> onto the entity, adding it if absent.</summary>
    internal static unsafe void WriteData<T>(EntityRef entity, T value) where T : unmanaged
    {
        if (!entity.IsAlive)
            throw new InvalidEntityException((uint)(entity.Inner.Bits & 0xFFFFFFFF));

        var typeId = ResolveTypeId<T>();
        var status = NativeMethods.acacia_entity_add_component(
            entity.Inner,
            typeId,
            (IntPtr)(&value),
            (UIntPtr)sizeof(T));

        if (status != StatusCode.Ok)
            throw new InvalidOperationException($"WriteData failed with status {status}.");
    }

    /// <summary>Remove raw ECS data of type <typeparamref name="T"/> from the entity.</summary>
    internal static void RemoveData<T>(EntityRef entity) where T : unmanaged
    {
        if (!entity.IsAlive)
            throw new InvalidEntityException((uint)(entity.Inner.Bits & 0xFFFFFFFF));

        var typeId = ResolveTypeId<T>();
        var status = NativeMethods.acacia_entity_remove_component(entity.Inner, typeId);

        if (status != StatusCode.Ok)
            throw new InvalidOperationException($"RemoveData failed with status {status}.");
    }

    /// <summary>Begin a zero-copy batched query over all archetypes that contain both component types.</summary>
    internal static unsafe ArchetypeQuery<T1, T2> Query<T1, T2>()
        where T1 : unmanaged
        where T2 : unmanaged
    {
        var ids = stackalloc ComponentTypeId[2];
        ids[0] = ResolveTypeId<T1>();
        ids[1] = ResolveTypeId<T2>();
        uint handle;
        var status = NativeMethods.acacia_query_begin((IntPtr)ids, 2, (IntPtr)(&handle));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException($"Query begin failed with status {status}.");
        return new ArchetypeQuery<T1, T2>(handle);
    }

    /// <summary>Begin a zero-copy batched query over all archetypes that contain three component types.</summary>
    internal static unsafe ArchetypeQuery<T1, T2, T3> Query<T1, T2, T3>()
        where T1 : unmanaged
        where T2 : unmanaged
        where T3 : unmanaged
    {
        var ids = stackalloc ComponentTypeId[3];
        ids[0] = ResolveTypeId<T1>();
        ids[1] = ResolveTypeId<T2>();
        ids[2] = ResolveTypeId<T3>();
        uint handle;
        var status = NativeMethods.acacia_query_begin((IntPtr)ids, 3, (IntPtr)(&handle));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException($"Query begin failed with status {status}.");
        return new ArchetypeQuery<T1, T2, T3>(handle);
    }

    /// <summary>Begin a zero-copy batched query over all archetypes that contain four component types.</summary>
    internal static unsafe ArchetypeQuery<T1, T2, T3, T4> Query<T1, T2, T3, T4>()
        where T1 : unmanaged
        where T2 : unmanaged
        where T3 : unmanaged
        where T4 : unmanaged
    {
        var ids = stackalloc ComponentTypeId[4];
        ids[0] = ResolveTypeId<T1>();
        ids[1] = ResolveTypeId<T2>();
        ids[2] = ResolveTypeId<T3>();
        ids[3] = ResolveTypeId<T4>();
        uint handle;
        var status = NativeMethods.acacia_query_begin((IntPtr)ids, 4, (IntPtr)(&handle));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException($"Query begin failed with status {status}.");
        return new ArchetypeQuery<T1, T2, T3, T4>(handle);
    }

    /// <summary>Add another instance of raw ECS data <typeparamref name="T"/> to the entity.</summary>
    internal static unsafe int AddDataInstance<T>(EntityRef entity, T value) where T : unmanaged
    {
        if (!entity.IsAlive)
            throw new InvalidEntityException((uint)(entity.Inner.Bits & 0xFFFFFFFF));

        var typeId = ResolveTypeId<T>();
        int index;
        var status = NativeMethods.acacia_entity_add_instance(
            entity.Inner,
            typeId,
            (IntPtr)(&value),
            (UIntPtr)sizeof(T),
            (IntPtr)(&index));

        if (status != StatusCode.Ok)
            throw new InvalidOperationException($"AddDataInstance failed with status {status}.");

        return index;
    }

    /// <summary>Get the total number of raw data instances of <typeparamref name="T"/> on the entity.</summary>
    internal static int GetDataInstanceCount<T>(EntityRef entity) where T : unmanaged
    {
        var typeId = ResolveTypeId<T>();
        return NativeMethods.acacia_entity_get_instance_count(entity.Inner, typeId);
    }

    /// <summary>Read a specific raw data instance of <typeparamref name="T"/>.</summary>
    internal static unsafe T ReadDataInstance<T>(EntityRef entity, int instanceIndex) where T : unmanaged
    {
        if (!entity.IsAlive)
            throw new InvalidEntityException((uint)(entity.Inner.Bits & 0xFFFFFFFF));

        var typeId = ResolveTypeId<T>();
        T value;
        var status = NativeMethods.acacia_entity_get_instance(
            entity.Inner,
            typeId,
            instanceIndex,
            (IntPtr)(&value),
            (uint)sizeof(T));

        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                $"ReadDataInstance[{instanceIndex}] failed with status {status}.");

        return value;
    }

    /// <summary>Remove an extra raw data instance of <typeparamref name="T"/> by extra-index.</summary>
    internal static void RemoveDataInstance<T>(EntityRef entity, int extraIndex) where T : unmanaged
    {
        if (!entity.IsAlive)
            throw new InvalidEntityException((uint)(entity.Inner.Bits & 0xFFFFFFFF));

        var typeId = ResolveTypeId<T>();
        var status = NativeMethods.acacia_entity_remove_instance(entity.Inner, typeId, extraIndex);

        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                $"RemoveDataInstance[{extraIndex}] failed with status {status}.");
    }

    private static ComponentTypeId ResolveTypeId<T>() where T : unmanaged
    {
        if (!ComponentTypeSlot<T>.Registered)
            throw new InvalidOperationException(
                "Component type has not been registered. Call Ecs.RegisterComponentTypeId<T>() at startup.");
        return ComponentTypeSlot<T>.TypeId;
    }
}
