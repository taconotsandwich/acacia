using System.ComponentModel;

namespace Acacia.Engine;

/// <summary>
/// GCHandle allocation and retrieval for managed script instances.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class MarshalHelper
{
    private static readonly object Gate = new();
    private static readonly HashSet<ulong> Allocated = new();

    /// <summary>Allocate a GCHandle for a behaviour and return its integer value.</summary>
    public static ulong Alloc(AcaciaScript behaviour) => AllocTarget(behaviour);

    /// <summary>
    /// Allocate a GCHandle for an object the native side holds and return its
    /// integer value. Administrative play exit frees it with the rest.
    /// </summary>
    internal static ulong AllocTarget(object target)
    {
        var handle = System.Runtime.InteropServices.GCHandle.Alloc(target);
        ulong value = (ulong)System.Runtime.InteropServices.GCHandle.ToIntPtr(handle);
        lock (Gate)
        {
            if (Allocated.Add(value))
                return value;
        }
        handle.Free();
        throw new InvalidOperationException("GCHandle allocation reused a live handle value.");
    }

    /// <summary>Retrieve the behaviour from a GCHandle integer value.</summary>
    public static AcaciaScript? GetBehaviour(ulong handleValue) => GetTarget<AcaciaScript>(handleValue);

    /// <summary>
    /// The object a live handle this helper allocated holds, when it is a
    /// <typeparamref name="T"/>; null for any other value.
    /// </summary>
    internal static T? GetTarget<T>(ulong handleValue)
        where T : class
    {
        if (handleValue == 0)
            return null;
        lock (Gate)
        {
            if (!Allocated.Contains(handleValue))
                return null;
            var handle = System.Runtime.InteropServices.GCHandle.FromIntPtr((IntPtr)handleValue);
            return handle.Target as T;
        }
    }

    /// <summary>Free a GCHandle by its integer value.</summary>
    public static void Free(ulong handleValue)
    {
        if (handleValue == 0)
            return;
        lock (Gate)
        {
            if (!Allocated.Contains(handleValue))
                return;
            var handle = System.Runtime.InteropServices.GCHandle.FromIntPtr((IntPtr)handleValue);
            handle.Free();
            Allocated.Remove(handleValue);
        }
    }

    internal static void FreeAllForAdministrativeExit()
    {
        ulong[] handles;
        lock (Gate)
            handles = Allocated.ToArray();

        List<Exception>? failures = null;
        foreach (ulong handle in handles)
        {
            try
            {
                Free(handle);
            }
            catch (Exception exception)
            {
                (failures ??= new List<Exception>()).Add(exception);
            }
        }

        int remaining;
        lock (Gate)
            remaining = Allocated.Count;
        if (remaining != 0 && failures is null)
        {
            failures = new List<Exception>
            {
                new InvalidOperationException($"Administrative play exit left {remaining} allocated GC handle(s)."),
            };
        }
        if (failures is not null)
            throw new AggregateException("Administrative GC handle release failed.", failures);
    }

    internal static int AllocatedCount
    {
        get
        {
            lock (Gate)
                return Allocated.Count;
        }
    }
}
