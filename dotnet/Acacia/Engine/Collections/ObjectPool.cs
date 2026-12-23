namespace Acacia.Engine.Collections;

/// <summary>
/// A pool of reusable values, so a game reuses its bullets or effects instead of making and
/// dropping one each time. <see cref="Get"/> hands out a released value when the pool holds one and
/// makes a new one otherwise; <see cref="Release"/> takes a value back and keeps it for the next
/// <see cref="Get"/>, or destroys it when the pool already holds <see cref="MaxSize"/> released
/// values. Pure managed implementation; no FFI.
/// </summary>
/// <typeparam name="T">Value type. Any managed or unmanaged type.</typeparam>
public sealed class ObjectPool<T>
{
    private readonly Func<T> _create;
    private readonly List<T> _inactive = new();
    private int _active;

    /// <summary>
    /// An empty pool that makes values with <paramref name="create"/> and keeps at most
    /// <paramref name="maxSize"/> released values.
    /// </summary>
    /// <exception cref="ArgumentNullException"><paramref name="create"/> is null.</exception>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="maxSize"/> is zero or negative.</exception>
    public ObjectPool(Func<T> create, int maxSize)
    {
        ArgumentNullException.ThrowIfNull(create);
        if (maxSize <= 0)
            throw new ArgumentOutOfRangeException(nameof(maxSize), maxSize, "Max size must be positive.");

        _create = create;
        MaxSize = maxSize;
    }

    /// <summary>Runs on every value <see cref="Get"/> hands out, new or reused.</summary>
    public Action<T>? OnGet { get; set; }

    /// <summary>Runs on every value <see cref="Release"/> takes back, before the pool keeps or destroys it.</summary>
    public Action<T>? OnRelease { get; set; }

    /// <summary>
    /// Receives every value the pool lets go: a release past <see cref="MaxSize"/> and
    /// <see cref="Clear"/>.
    /// </summary>
    public Action<T>? OnDestroy { get; set; }

    /// <summary>The most released values the pool keeps.</summary>
    public int MaxSize { get; }

    /// <summary>The values handed out and not yet back, plus the released values the pool holds.</summary>
    public int CountAll => _active + _inactive.Count;

    /// <summary>The values handed out and not yet back.</summary>
    public int CountActive => _active;

    /// <summary>The released values the pool holds for the next <see cref="Get"/>.</summary>
    public int CountInactive => _inactive.Count;

    /// <summary>
    /// The most recently released value, or a new one when the pool holds none, after
    /// <see cref="OnGet"/> has run on it.
    /// </summary>
    public T Get()
    {
        T value;
        int last = _inactive.Count - 1;
        if (last >= 0)
        {
            value = _inactive[last];
            _inactive.RemoveAt(last);
        }
        else
        {
            value = _create();
        }

        OnGet?.Invoke(value);
        _active++;
        return value;
    }

    /// <summary>
    /// Take <paramref name="value"/> back: run <see cref="OnRelease"/> on it, then keep it for a later
    /// <see cref="Get"/>, or destroy it when the pool already holds <see cref="MaxSize"/> released
    /// values.
    /// </summary>
    /// <exception cref="InvalidOperationException">
    /// Every value the pool handed out is back already, or the pool already holds this object.
    /// </exception>
    public void Release(T value)
    {
        if (_active == 0)
            throw new InvalidOperationException("ObjectPool has handed out no value that is not back already.");
        if (!typeof(T).IsValueType)
        {
            foreach (T held in _inactive)
            {
                if (ReferenceEquals(held, value))
                    throw new InvalidOperationException("ObjectPool already holds this object.");
            }
        }

        _active--;
        OnRelease?.Invoke(value);
        if (_inactive.Count < MaxSize)
            _inactive.Add(value);
        else
            OnDestroy?.Invoke(value);
    }

    /// <summary>
    /// Destroy every released value the pool holds. The values handed out stay counted and can still
    /// be released.
    /// </summary>
    public void Clear()
    {
        T[] released = _inactive.ToArray();
        _inactive.Clear();
        if (OnDestroy is { } onDestroy)
        {
            foreach (T value in released)
                onDestroy(value);
        }
    }
}
