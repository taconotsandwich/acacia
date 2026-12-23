using System.Buffers;
using System.Runtime.InteropServices;

namespace Acacia.Engine.Collections;

/// <summary>
/// Runs a native container query and copies its results into a caller span or list. Every
/// native query writes as many results as fit in its buffer and returns the total match count,
/// so a span learns how many matches it missed and a list can grow until it holds them all.
/// </summary>
internal static class NativeQuery
{
    private const int MinimumListCapacity = 16;

    /// <summary>
    /// A native query: writes up to <paramref name="capacity"/> results to
    /// <paramref name="buffer"/> and returns the total match count.
    /// </summary>
    internal delegate int Run<TState>(ulong handle, in TState state, IntPtr buffer, int capacity);

    /// <summary>Converts one native result into the value a caller receives.</summary>
    internal delegate T Convert<TNative, out T>(TNative item);

    /// <summary>
    /// Copies the matches into <paramref name="results"/>, as many as fit, and returns the total
    /// match count, which exceeds the span's length when some matches did not fit.
    /// </summary>
    internal static unsafe int IntoSpan<TState, TNative, T>(
        NativeCollectionHandle handle,
        string ownerType,
        in TState state,
        Span<T> results,
        Run<TState> run,
        Convert<TNative, T> convert
    )
        where TNative : unmanaged
    {
        ulong raw = handle.Acquire(ownerType, out bool retained);
        try
        {
            TNative[] buffer = ArrayPool<TNative>.Shared.Rent(results.Length);
            try
            {
                int total;
                fixed (TNative* p = buffer)
                    total = Check(run(raw, in state, (IntPtr)p, results.Length));
                int copied = Math.Min(total, results.Length);
                for (int i = 0; i < copied; i++)
                    results[i] = convert(buffer[i]);
                return total;
            }
            finally
            {
                ArrayPool<TNative>.Shared.Return(buffer);
            }
        }
        finally
        {
            if (retained)
                handle.DangerousRelease();
        }
    }

    /// <summary>
    /// Clears <paramref name="results"/>, fills it with every match and returns the match count,
    /// the list's new length.
    /// </summary>
    internal static unsafe int IntoList<TState, TNative, T>(
        NativeCollectionHandle handle,
        string ownerType,
        in TState state,
        List<T> results,
        Run<TState> run,
        Convert<TNative, T> convert
    )
        where TNative : unmanaged
    {
        ArgumentNullException.ThrowIfNull(results);
        ulong raw = handle.Acquire(ownerType, out bool retained);
        try
        {
            int capacity = Math.Max(results.Capacity, MinimumListCapacity);
            while (true)
            {
                TNative[] buffer = ArrayPool<TNative>.Shared.Rent(capacity);
                try
                {
                    int total;
                    fixed (TNative* p = buffer)
                        total = Check(run(raw, in state, (IntPtr)p, buffer.Length));
                    if (total <= buffer.Length)
                    {
                        results.Clear();
                        CollectionsMarshal.SetCount(results, total);
                        Span<T> destination = CollectionsMarshal.AsSpan(results);
                        for (int i = 0; i < total; i++)
                            destination[i] = convert(buffer[i]);
                        return total;
                    }
                    capacity = total;
                }
                finally
                {
                    ArrayPool<TNative>.Shared.Return(buffer);
                }
            }
        }
        finally
        {
            if (retained)
                handle.DangerousRelease();
        }
    }

    private static int Check(int total) =>
        total >= 0
            ? total
            : throw new InvalidOperationException($"Native collection query returned a negative count ({total}).");
}
