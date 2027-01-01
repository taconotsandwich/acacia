using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Persistence;

/// <summary>
/// The stored options of the game, one value for each <see cref="OptionsAttribute"/> type, shared
/// with Rust scripts. <see cref="Get{T}"/> hands out the caller's own copy, and only
/// <see cref="Save{T}"/> and the resets change what is stored.
/// </summary>
public static class Options
{
    private static readonly object ListenersGate = new();
    private static readonly List<Listener> Listeners = new();
    private static ulong _nextHandle;

    /// <summary>
    /// The caller's own copy of the stored options, or a new T when none are stored. A change to it
    /// reaches the store only through <see cref="Save{T}"/>.
    /// </summary>
    public static T Get<T>()
        where T : class, new()
    {
        return Load<T>(PersistenceRegistry.GetOptionsTypeId<T>());
    }

    /// <summary>
    /// Save <paramref name="options"/> in place of the stored ones. Reads see it at once; the
    /// awaitable finishes once the write that carries it reaches storage, and throws if that write
    /// fails. A save that cannot start throws here.
    /// </summary>
    public static AcaciaAwaitable Save<T>(T options)
        where T : class, new()
    {
        ArgumentNullException.ThrowIfNull(options);
        return SaveCore(PersistenceRegistry.GetOptionsTypeId<T>(), options).Awaitable(CancellationToken.None);
    }

    /// <summary>Save a new T in place of the stored options, finishing as <see cref="Save{T}"/> does.</summary>
    public static AcaciaAwaitable Reset<T>()
        where T : class, new()
    {
        return Save(new T());
    }

    /// <summary>
    /// Set one stored field back to the value a new T starts with and save, finishing as
    /// <see cref="Save{T}"/> does.
    /// </summary>
    public static AcaciaAwaitable Reset<T>(string fieldName)
        where T : class, new()
    {
        global::Acacia.Engine.RuntimeReferenceGuards.RequireName(fieldName, nameof(fieldName));
        T options = Get<T>();
        ResetField(options, fieldName);
        return Save(options);
    }

    /// <summary>
    /// Subscribe to the saves of <typeparamref name="T"/>, by C# or Rust, resets among them.
    /// <paramref name="handler"/> runs on the script thread in the frame after a save, once for all
    /// the saves of T in one frame, with its own copy of the options as they are when it runs. Keep
    /// the handle to unsubscribe.
    /// </summary>
    public static OptionsChangedHandle OnChanged<T>(OptionsChangedHandler<T> handler)
        where T : class, new()
    {
        ArgumentNullException.ThrowIfNull(handler);
        ulong typeId = PersistenceRegistry.GetOptionsTypeId<T>();
        lock (ListenersGate)
        {
            var handle = new OptionsChangedHandle(++_nextHandle);
            Listeners.Add(new Listener(handle, typeId, () => handler(Load<T>(typeId))));
            return handle;
        }
    }

    /// <summary>
    /// Remove the subscription <see cref="OnChanged{T}"/> returned <paramref name="handle"/> for, and
    /// say whether it was still there. Its handler does not run any more.
    /// </summary>
    public static bool RemoveOnChanged(OptionsChangedHandle handle)
    {
        lock (ListenersGate)
            return Listeners.RemoveAll(listener => listener.Handle == handle) != 0;
    }

    internal static ulong TypeId<T>()
        where T : class, new()
    {
        return PersistenceRegistry.GetOptionsTypeId<T>();
    }

    // Sets one stored field back to the value a new T starts with.
    internal static void ResetField<T>(T instance, string fieldName)
        where T : class, new()
    {
        Dictionary<string, object> defaults = TreeSerializer.WriteTable(new T());
        if (!defaults.TryGetValue(fieldName, out object? value))
            throw new PersistenceException(
                PersistenceError.InvalidArgument,
                $"{typeof(T).FullName} stores no field '{fieldName}'."
            );
        var field = new Dictionary<string, object>(StringComparer.Ordinal) { [fieldName] = value };
        // The current version, so an upgrade does not take the one field for an older tree.
        if (defaults.TryGetValue(TreeWriter.VersionKey, out object? version))
            field[TreeWriter.VersionKey] = version;
        TreeSerializer.ReadInto(ref instance, field, TreeLoadMode.Strict);
    }

    /// <summary>Drop the subscriptions to the options type <paramref name="typeId"/> names, for leaving Play.</summary>
    internal static void ClearListeners(ulong typeId)
    {
        lock (ListenersGate)
            Listeners.RemoveAll(listener => listener.TypeId == typeId);
    }

    /// <summary>
    /// Run the handlers of every type saved since the last call. The engine calls it once a frame on
    /// the script thread, before the frame's scripts. A save a handler makes runs the handlers in the
    /// next call, and a handler that is removed does not run any more.
    /// </summary>
    internal static void DispatchChanges()
    {
        foreach (ulong typeId in DrainChanges())
        {
            Listener[] listeners;
            lock (ListenersGate)
                listeners = Listeners.Where(listener => listener.TypeId == typeId).ToArray();
            foreach (Listener listener in listeners)
            {
                lock (ListenersGate)
                {
                    if (!Listeners.Contains(listener))
                        continue;
                }
                try
                {
                    listener.Invoke();
                }
                catch (Exception error) when (!ScriptBridge.IsDispatchFatal(error))
                {
                    Console.Error.WriteLine($"[Acacia.Persistence] An options handler failed: {error}");
                }
            }
        }
    }

    private static unsafe ReadOnlySpan<ulong> DrainChanges()
    {
        var pending = new ulong[4];
        while (true)
        {
            uint count = 0;
            StatusCode status;
            fixed (ulong* ids = pending)
                status = NativeMethods.acacia_options_poll_changes((nint)ids, (uint)pending.Length, (nint)(&count));
            if (status == StatusCode.MissingRequiredComponent)
            {
                NativeMethods.acacia_error_clear();
                return default;
            }
            if (status != StatusCode.Ok)
                throw PersistenceException.Failure("Failed to poll options changes", status);
            if (count <= pending.Length)
                return pending.AsSpan(0, (int)count);
            pending = new ulong[checked((int)count)];
        }
    }

    private static unsafe T Load<T>(ulong typeId)
        where T : class, new()
    {
        var bytes = Array.Empty<byte>();
        while (true)
        {
            uint required = 0;
            StatusCode status;
            fixed (byte* data = bytes)
                status = NativeMethods.acacia_options_load(
                    typeId,
                    (IntPtr)data,
                    (uint)bytes.Length,
                    (IntPtr)(&required)
                );
            if (status == StatusCode.ComponentNotFound)
            {
                // A type never saved reads as a new T, and nothing is stored until a save.
                NativeMethods.acacia_error_clear();
                return new T();
            }
            if (status != StatusCode.Ok)
                throw PersistenceException.Failure("Failed to load options", status);
            if (required > bytes.Length)
            {
                bytes = new byte[checked((int)required)];
                continue;
            }
            try
            {
                return TreeSerializer.Read<T>(bytes.AsSpan(0, (int)required), TreeLoadMode.Strict);
            }
            catch (TreeValueException error)
            {
                throw PersistenceException.Serialization(error);
            }
        }
    }

    private static unsafe NativeSaveOperation SaveCore<T>(ulong typeId, T options)
        where T : class, new()
    {
        byte[] encoded;
        try
        {
            encoded = TreeSerializer.Write(options);
        }
        catch (TreeValueException error)
        {
            throw PersistenceException.Serialization(error);
        }
        fixed (byte* dataPtr = encoded)
        {
            ulong write = NativeMethods.acacia_options_save(typeId, (IntPtr)dataPtr, (uint)encoded.Length);
            return NativeSaveOperation.Track(write, "Failed to save options");
        }
    }

    private sealed record Listener(OptionsChangedHandle Handle, ulong TypeId, Action Invoke);
}
