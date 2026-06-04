
#nullable enable

using System;
using System.Collections.Generic;

namespace Acacia.Engine.Behavior;

/// <summary>
/// A small, typed key/value scratch store shared by the leaves of a single behavior graph. Use it for
/// transient per-agent working memory that does not warrant an ECS component (a chosen target, an
/// accumulated timer, a cached path index, and so on).
/// </summary>
/// <remarks>
/// The blackboard is intentionally minimal and single-threaded: a behavior graph is ticked from one
/// thread at a time, so no synchronization is performed. Values are stored boxed under string keys;
/// prefer ECS components (reachable from a leaf via <c>Get&lt;T&gt;()</c>/<c>Require&lt;T&gt;()</c>) for
/// data other systems must observe, and reserve the blackboard for graph-private state.
/// </remarks>
public sealed class Blackboard
{
    private readonly Dictionary<string, object?> _values = new(StringComparer.Ordinal);

    /// <summary>Gets the number of entries currently stored.</summary>
    public int Count => _values.Count;

    /// <summary>Stores <paramref name="value"/> under <paramref name="key"/>, overwriting any existing entry.</summary>
    /// <typeparam name="T">The value type.</typeparam>
    /// <param name="key">The entry key.</param>
    /// <param name="value">The value to store.</param>
    /// <exception cref="ArgumentNullException"><paramref name="key"/> is <see langword="null"/>.</exception>
    public void Set<T>(string key, T value)
    {
        BehaviorGuards.RequireName(key, nameof(key));
        _values[key] = value;
    }

    /// <summary>Attempts to read the entry stored under <paramref name="key"/> as <typeparamref name="T"/>.</summary>
    /// <typeparam name="T">The expected value type.</typeparam>
    /// <param name="key">The entry key.</param>
    /// <param name="value">The retrieved value, or <see langword="default"/> when absent or of a different type.</param>
    /// <returns><see langword="true"/> if a value of the requested type was found.</returns>
    /// <exception cref="ArgumentNullException"><paramref name="key"/> is <see langword="null"/>.</exception>
    public bool TryGet<T>(string key, out T value)
    {
        BehaviorGuards.RequireName(key, nameof(key));
        if (_values.TryGetValue(key, out var stored) && stored is T typed)
        {
            value = typed;
            return true;
        }

        value = default!;
        return false;
    }

    /// <summary>Reads the entry stored under <paramref name="key"/>, or returns <paramref name="fallback"/> when absent.</summary>
    /// <typeparam name="T">The expected value type.</typeparam>
    /// <param name="key">The entry key.</param>
    /// <param name="fallback">The value returned when no matching entry exists.</param>
    /// <returns>The stored value, or <paramref name="fallback"/>.</returns>
    public T GetOrDefault<T>(string key, T fallback = default!) =>
        TryGet<T>(key, out var value) ? value : fallback;

    /// <summary>Gets a value indicating whether an entry exists under <paramref name="key"/>.</summary>
    /// <param name="key">The entry key.</param>
    /// <exception cref="ArgumentNullException"><paramref name="key"/> is <see langword="null"/>.</exception>
    public bool Has(string key)
    {
        BehaviorGuards.RequireName(key, nameof(key));
        return _values.ContainsKey(key);
    }

    /// <summary>Removes the entry stored under <paramref name="key"/>, if present.</summary>
    /// <param name="key">The entry key.</param>
    /// <returns><see langword="true"/> if an entry was removed.</returns>
    /// <exception cref="ArgumentNullException"><paramref name="key"/> is <see langword="null"/>.</exception>
    public bool Remove(string key)
    {
        BehaviorGuards.RequireName(key, nameof(key));
        return _values.Remove(key);
    }

    /// <summary>Removes all entries.</summary>
    public void Clear() => _values.Clear();
}
