#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING

namespace Acacia.Engine.Networking;

internal sealed class JoinTicketReplayCache
{
    private readonly ReplayEntry[] _heap;
    private readonly Dictionary<JoinTicketNonce, int> _indices;
    private int _count;

    internal JoinTicketReplayCache(int capacity)
    {
        if (capacity is < 1 or > JoinTicketWire.MaxReplayCapacity)
            throw new ArgumentOutOfRangeException(nameof(capacity));
        _heap = new ReplayEntry[capacity];
        _indices = new Dictionary<JoinTicketNonce, int>(capacity);
    }

    internal int Count => _count;

    internal bool TrySpend(
        JoinTicketNonce nonce,
        long expiresAt,
        long oldestAcceptedExpiration)
    {
        if (_indices.TryGetValue(nonce, out int existingIndex))
        {
            if (_heap[existingIndex].ExpiresAt >= oldestAcceptedExpiration)
                return false;
            RemoveAt(existingIndex);
        }

        if (_count == _heap.Length)
        {
            if (_heap[0].ExpiresAt >= oldestAcceptedExpiration)
                return false;
            RemoveAt(0);
        }

        int index = _count;
        _indices.Add(nonce, index);
        _heap[index] = new ReplayEntry(nonce, expiresAt);
        _count++;
        SiftUp(index);
        return true;
    }

    internal void Clear()
    {
        _indices.Clear();
        Array.Clear(_heap, 0, _count);
        _count = 0;
    }

    private void RemoveAt(int index)
    {
        ReplayEntry removed = _heap[index];
        _indices.Remove(removed.Nonce);
        int lastIndex = --_count;
        if (index == lastIndex)
        {
            _heap[lastIndex] = default;
            return;
        }

        ReplayEntry moved = _heap[lastIndex];
        _heap[lastIndex] = default;
        _heap[index] = moved;
        _indices[moved.Nonce] = index;
        if (index > 0 && Compare(moved, _heap[(index - 1) / 2]) < 0)
            SiftUp(index);
        else
            SiftDown(index);
    }

    private void SiftUp(int index)
    {
        ReplayEntry entry = _heap[index];
        while (index > 0)
        {
            int parentIndex = (index - 1) / 2;
            ReplayEntry parent = _heap[parentIndex];
            if (Compare(entry, parent) >= 0)
                break;
            _heap[index] = parent;
            _indices[parent.Nonce] = index;
            index = parentIndex;
        }
        _heap[index] = entry;
        _indices[entry.Nonce] = index;
    }

    private void SiftDown(int index)
    {
        ReplayEntry entry = _heap[index];
        int half = _count / 2;
        while (index < half)
        {
            int childIndex = (index * 2) + 1;
            ReplayEntry child = _heap[childIndex];
            int rightIndex = childIndex + 1;
            if (rightIndex < _count && Compare(_heap[rightIndex], child) < 0)
            {
                childIndex = rightIndex;
                child = _heap[rightIndex];
            }
            if (Compare(entry, child) <= 0)
                break;
            _heap[index] = child;
            _indices[child.Nonce] = index;
            index = childIndex;
        }
        _heap[index] = entry;
        _indices[entry.Nonce] = index;
    }

    private static int Compare(ReplayEntry left, ReplayEntry right)
    {
        int expirationOrder = left.ExpiresAt.CompareTo(right.ExpiresAt);
        if (expirationOrder != 0)
            return expirationOrder;
        int highOrder = left.Nonce.High.CompareTo(right.Nonce.High);
        return highOrder != 0 ? highOrder : left.Nonce.Low.CompareTo(right.Nonce.Low);
    }

    private readonly record struct ReplayEntry(JoinTicketNonce Nonce, long ExpiresAt);
}
#endif
