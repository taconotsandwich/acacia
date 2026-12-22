namespace Acacia.Engine.Collections;

/// <summary>
/// Fixed-capacity FIFO circular buffer with configurable behavior when full.
/// Pure managed implementation; no FFI.
/// </summary>
/// <typeparam name="T">Element type. Any managed or unmanaged type.</typeparam>
public sealed class RingBuffer<T>
{
    private readonly T[] _storage;
    private readonly OverflowPolicy _policy;
    private int _readHead;
    private int _count;

    /// <summary>
    /// Create a buffer of the given fixed <paramref name="capacity"/>.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="capacity"/> is zero or negative.</exception>
    public RingBuffer(int capacity, OverflowPolicy policy = OverflowPolicy.Error)
    {
        if (capacity <= 0)
            throw new ArgumentOutOfRangeException(nameof(capacity), capacity, "Capacity must be positive.");
        global::Acacia.Engine.EnumGuards.ThrowIfUndefined(policy, nameof(policy));

        _storage = new T[capacity];
        _policy = policy;
        _readHead = 0;
        _count = 0;
    }

    /// <summary>Maximum number of elements this buffer can hold.</summary>
    public int Capacity => _storage.Length;

    /// <summary>Number of elements currently in the buffer.</summary>
    public int Count => _count;

    /// <summary>True when the buffer contains no elements.</summary>
    public bool IsEmpty => _count == 0;

    /// <summary>True when the buffer is at capacity.</summary>
    public bool IsFull => _count == _storage.Length;

    /// <summary>The front (oldest) element. Throws when the buffer is empty.</summary>
    /// <exception cref="InvalidOperationException">The buffer is empty.</exception>
    public T Front
    {
        get
        {
            if (_count == 0)
                throw new InvalidOperationException("RingBuffer is empty.");
            return _storage[_readHead];
        }
    }

    /// <summary>The back (newest) element. Throws when the buffer is empty.</summary>
    /// <exception cref="InvalidOperationException">The buffer is empty.</exception>
    public T Back
    {
        get
        {
            if (_count == 0)
                throw new InvalidOperationException("RingBuffer is empty.");
            int backIndex = (_readHead + _count - 1) % _storage.Length;
            return _storage[backIndex];
        }
    }

    /// <summary>Read or replace an element by position from the front. <c>this[0]</c> is the oldest element.</summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="index"/> is outside <c>[0, Count)</c>.</exception>
    public T this[int index]
    {
        get => _storage[Physical(index)];
        set => _storage[Physical(index)] = value;
    }

    private int Physical(int index)
    {
        if ((uint)index >= (uint)_count)
            throw new ArgumentOutOfRangeException(
                nameof(index),
                index,
                "Index is outside the current element range [0, Count)."
            );
        return (_readHead + index) % _storage.Length;
    }

    /// <summary>
    /// Push <paramref name="value"/> to the back of the buffer.
    /// </summary>
    /// <exception cref="InvalidOperationException">
    /// The buffer is full and was constructed with <see cref="OverflowPolicy.Error"/>.
    /// </exception>
    public void Push(T value)
    {
        if (_count == _storage.Length)
        {
            if (_policy == OverflowPolicy.Error)
                throw new InvalidOperationException("RingBuffer is full and overflow policy is Error.");

            // OverwriteOldest: advance read head, drop the oldest, then write at the (new) back slot.
            int writeIndex = _readHead;
            _storage[writeIndex] = value;
            _readHead = (_readHead + 1) % _storage.Length;
            return;
        }

        int slot = (_readHead + _count) % _storage.Length;
        _storage[slot] = value;
        _count++;
    }

    /// <summary>Pop and return the front (oldest) element.</summary>
    /// <exception cref="InvalidOperationException">The buffer is empty.</exception>
    public T Pop()
    {
        if (_count == 0)
            throw new InvalidOperationException("RingBuffer is empty.");

        T value = _storage[_readHead];
        _storage[_readHead] = default!;
        _readHead = (_readHead + 1) % _storage.Length;
        _count--;
        return value;
    }

    /// <summary>Try to pop the front element. Returns <c>false</c> without throwing if the buffer is empty.</summary>
    public bool TryPop(out T value)
    {
        if (_count == 0)
        {
            value = default!;
            return false;
        }

        value = _storage[_readHead];
        _storage[_readHead] = default!;
        _readHead = (_readHead + 1) % _storage.Length;
        _count--;
        return true;
    }

    /// <summary>Remove all elements. Capacity is unchanged.</summary>
    public void Clear()
    {
        if (_count > 0)
        {
            // Null out slots so references are not retained.
            for (int i = 0; i < _count; i++)
            {
                int physical = (_readHead + i) % _storage.Length;
                _storage[physical] = default!;
            }
        }
        _readHead = 0;
        _count = 0;
    }
}
