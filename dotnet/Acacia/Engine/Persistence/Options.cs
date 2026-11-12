using Acacia.Engine.Serialization;

namespace Acacia.Engine.Persistence;

public delegate void OptionsChangedHandler<T>(T options) where T : class, new();

public static class Options
{
    public static T Get<T>() where T : class, new()
    {
        ulong typeId = PersistenceRegistry.GetOptionsTypeId<T>();

        lock (OptionsSlot<T>.Gate)
        {
            if (OptionsSlot<T>.Instance is not null)
                return OptionsSlot<T>.Instance;

            if (TryLoad(typeId, out T loaded))
            {
                OptionsSlot<T>.Instance = loaded;
                return loaded;
            }

            var defaults = new T();
            SaveCore(typeId, defaults);
            OptionsSlot<T>.Instance = defaults;
            return defaults;
        }
    }

    public static void Save<T>() where T : class, new()
    {
        ulong typeId = PersistenceRegistry.GetOptionsTypeId<T>();

        T instance;
        OptionsChangedHandler<T>? changed;
        lock (OptionsSlot<T>.Gate)
        {
            instance = Get<T>();
            SaveCore(typeId, instance);
            changed = OptionsSlot<T>.Changed;
        }

        changed?.Invoke(instance);
    }

    public static void Reset<T>() where T : class, new()
    {
        ulong typeId = PersistenceRegistry.GetOptionsTypeId<T>();

        T defaults;
        OptionsChangedHandler<T>? changed;
        lock (OptionsSlot<T>.Gate)
        {
            defaults = new T();
            SaveCore(typeId, defaults);
            OptionsSlot<T>.Instance = defaults;
            changed = OptionsSlot<T>.Changed;
        }

        changed?.Invoke(defaults);
    }

    public static void Reset<T>(string fieldName) where T : class, new()
    {
        global::Acacia.Engine.RuntimeReferenceGuards.RequireName(fieldName, nameof(fieldName));
        ulong typeId = PersistenceRegistry.GetOptionsTypeId<T>();

        T instance;
        OptionsChangedHandler<T>? changed;
        lock (OptionsSlot<T>.Gate)
        {
            instance = Get<T>();
            ResetField(instance, fieldName);
            SaveCore(typeId, instance);
            changed = OptionsSlot<T>.Changed;
        }

        changed?.Invoke(instance);
    }

    public static void OnChanged<T>(OptionsChangedHandler<T> handler) where T : class, new()
    {
        ArgumentNullException.ThrowIfNull(handler);
        _ = PersistenceRegistry.GetOptionsTypeId<T>();
        lock (OptionsSlot<T>.Gate)
            OptionsSlot<T>.Changed += handler;
    }

    public static void RemoveOnChanged<T>(OptionsChangedHandler<T> handler) where T : class, new()
    {
        ArgumentNullException.ThrowIfNull(handler);
        _ = PersistenceRegistry.GetOptionsTypeId<T>();
        lock (OptionsSlot<T>.Gate)
            OptionsSlot<T>.Changed -= handler;
    }

    internal static ulong TypeId<T>() where T : class, new()
    {
        return PersistenceRegistry.GetOptionsTypeId<T>();
    }

    // Sets one stored field back to the value a new T starts with.
    internal static void ResetField<T>(T instance, string fieldName) where T : class, new()
    {
        Dictionary<string, object> defaults = TreeSerializer.WriteTable(new T());
        if (!defaults.TryGetValue(fieldName, out object? value))
            throw new MissingMemberException(typeof(T).FullName, fieldName);
        var field = new Dictionary<string, object>(StringComparer.Ordinal) { [fieldName] = value };
        // The current version, so an upgrade does not take the one field for an older tree.
        if (defaults.TryGetValue(TreeWriter.VersionKey, out object? version))
            field[TreeWriter.VersionKey] = version;
        TreeSerializer.ReadInto(ref instance, field, TreeLoadMode.Strict);
    }

    internal static void TrackTypeForPlayExit<T>() where T : class, new()
    {
        PersistenceRegistry.RegisterGameplayReset(ClearForPlayExit<T>);
    }

    private static void ClearForPlayExit<T>() where T : class, new()
    {
        lock (OptionsSlot<T>.Gate)
        {
            OptionsSlot<T>.Instance = null;
            OptionsSlot<T>.Changed = null;
        }
    }

    private static unsafe bool TryLoad<T>(
        ulong typeId,
        out T options)
        where T : class, new()
    {
        uint required = 0;
        StatusCode status = global::Acacia.Engine.NativeMethods.acacia_options_load(
            typeId,
            IntPtr.Zero,
            0,
            (IntPtr)(&required));

        if (status == StatusCode.ComponentNotFound)
        {
            global::Acacia.Engine.NativeMethods.acacia_clear_error();
            options = new T();
            return false;
        }
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                global::Acacia.Engine.NativeErrors.Describe("Failed to query options size", status));

        while (true)
        {
            var bytes = new byte[required];
            fixed (byte* ptr = bytes)
            {
                status = global::Acacia.Engine.NativeMethods.acacia_options_load(
                    typeId,
                    bytes.Length == 0 ? IntPtr.Zero : (IntPtr)ptr,
                    required,
                    (IntPtr)(&required));
            }

            if (status == StatusCode.ComponentNotFound)
            {
                global::Acacia.Engine.NativeMethods.acacia_clear_error();
                options = new T();
                return false;
            }
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(
                    global::Acacia.Engine.NativeErrors.Describe("Failed to load options", status));

            if (required <= bytes.Length)
            {
                if (required < bytes.Length)
                    Array.Resize(ref bytes, checked((int)required));
                options = TreeSerializer.Read<T>(bytes, TreeLoadMode.Strict);
                return true;
            }
        }
    }

    private static unsafe void SaveCore<T>(
        ulong typeId,
        T options)
        where T : class, new()
    {
        byte[] encoded = TreeSerializer.Write(options);
        fixed (byte* dataPtr = encoded)
        {
            StatusCode status = global::Acacia.Engine.NativeMethods.acacia_options_save(
                typeId,
                encoded.Length == 0 ? IntPtr.Zero : (IntPtr)dataPtr,
                (uint)encoded.Length);

            if (status != StatusCode.Ok)
                throw new InvalidOperationException(
                    global::Acacia.Engine.NativeErrors.Describe("Failed to save options", status));
        }
    }

    private static class OptionsSlot<T> where T : class, new()
    {
        internal static readonly object Gate = new();
        internal static T? Instance;
        internal static OptionsChangedHandler<T>? Changed;
    }
}
