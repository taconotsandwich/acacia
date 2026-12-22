using Acacia.Engine.Collections;
using Xunit;

namespace Acacia.Engine.Tests;

public class CollectionsRingBufferTests
{
    [Fact]
    public void Constructor_NegativeOrZeroCapacity_Throws()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new RingBuffer<int>(0));
        Assert.Throws<ArgumentOutOfRangeException>(() => new RingBuffer<int>(-1));
    }

    [Fact]
    public void Constructor_InvalidOverflowPolicy_Throws()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new RingBuffer<int>(4, (OverflowPolicy)255));
    }

    [Fact]
    public void Empty_NewBuffer_HasCorrectState()
    {
        var rb = new RingBuffer<int>(4);
        Assert.Equal(0, rb.Count);
        Assert.Equal(4, rb.Capacity);
        Assert.True(rb.IsEmpty);
        Assert.False(rb.IsFull);
    }

    [Fact]
    public void PushPop_MaintainsFifoOrder()
    {
        var rb = new RingBuffer<int>(4);
        rb.Push(10);
        rb.Push(20);
        rb.Push(30);

        Assert.Equal(3, rb.Count);
        Assert.Equal(10, rb.Pop());
        Assert.Equal(20, rb.Pop());
        Assert.Equal(30, rb.Pop());
        Assert.True(rb.IsEmpty);
    }

    [Fact]
    public void Push_ErrorPolicy_ThrowsWhenFull()
    {
        var rb = new RingBuffer<int>(2, OverflowPolicy.Error);
        rb.Push(1);
        rb.Push(2);
        Assert.True(rb.IsFull);
        Assert.Throws<InvalidOperationException>(() => rb.Push(3));

        Assert.Equal(2, rb.Count);
        Assert.Equal(1, rb.Pop());
        Assert.Equal(2, rb.Pop());
    }

    [Fact]
    public void Push_OverwriteOldestPolicy_DropsFrontAndKeepsCapacity()
    {
        var rb = new RingBuffer<int>(3, OverflowPolicy.OverwriteOldest);
        rb.Push(1);
        rb.Push(2);
        rb.Push(3);
        rb.Push(4); // overwrites 1
        rb.Push(5); // overwrites 2

        Assert.Equal(3, rb.Count);
        Assert.Equal(3, rb[0]);
        Assert.Equal(4, rb[1]);
        Assert.Equal(5, rb[2]);
        Assert.Equal(3, rb.Front);
        Assert.Equal(5, rb.Back);
    }

    [Fact]
    public void Pop_EmptyBuffer_Throws()
    {
        var rb = new RingBuffer<int>(2);
        Assert.Throws<InvalidOperationException>(() => rb.Pop());
    }

    [Fact]
    public void TryPop_EmptyBuffer_ReturnsFalse()
    {
        var rb = new RingBuffer<int>(2);
        Assert.False(rb.TryPop(out int value));
        Assert.Equal(0, value);
    }

    [Fact]
    public void TryPop_NonEmpty_ReturnsValueAndAdvances()
    {
        var rb = new RingBuffer<int>(2);
        rb.Push(7);
        rb.Push(8);

        Assert.True(rb.TryPop(out int first));
        Assert.Equal(7, first);
        Assert.True(rb.TryPop(out int second));
        Assert.Equal(8, second);
        Assert.False(rb.TryPop(out _));
    }

    [Fact]
    public void Front_EmptyBuffer_Throws()
    {
        var rb = new RingBuffer<int>(2);
        Assert.Throws<InvalidOperationException>(() => rb.Front);
    }

    [Fact]
    public void Back_EmptyBuffer_Throws()
    {
        var rb = new RingBuffer<int>(2);
        Assert.Throws<InvalidOperationException>(() => rb.Back);
    }

    [Fact]
    public void Indexer_OutOfRange_Throws()
    {
        var rb = new RingBuffer<int>(4);
        rb.Push(1);
        rb.Push(2);

        Assert.Throws<ArgumentOutOfRangeException>(() => rb[-1]);
        Assert.Throws<ArgumentOutOfRangeException>(() => rb[2]);
        Assert.Throws<ArgumentOutOfRangeException>(() => rb[3]);
    }

    [Fact]
    public void Indexer_MapsCorrectlyThroughWrap()
    {
        var rb = new RingBuffer<int>(4);
        rb.Push(1);
        rb.Push(2);
        rb.Push(3);
        Assert.Equal(1, rb.Pop());
        Assert.Equal(2, rb.Pop());
        // Now read head is at position 2 of underlying storage; pushing again wraps.
        rb.Push(4);
        rb.Push(5);
        rb.Push(6);

        Assert.Equal(4, rb.Count);
        Assert.Equal(3, rb[0]);
        Assert.Equal(4, rb[1]);
        Assert.Equal(5, rb[2]);
        Assert.Equal(6, rb[3]);
        Assert.Equal(3, rb.Front);
        Assert.Equal(6, rb.Back);
    }

    [Fact]
    public void IndexerSet_ReplacesTheElementThroughWrapAndRefusesAnIndexOutOfRange()
    {
        var rb = new RingBuffer<int>(3);
        rb.Push(1);
        rb.Push(2);
        rb.Push(3);
        Assert.Equal(1, rb.Pop());
        rb.Push(4);

        rb[2] = 40;
        rb[0] = 20;

        Assert.Equal(new[] { 20, 3, 40 }, new[] { rb[0], rb[1], rb[2] });
        Assert.Equal((20, 40), (rb.Front, rb.Back));
        Assert.Throws<ArgumentOutOfRangeException>(() => rb[-1] = 0);
        Assert.Throws<ArgumentOutOfRangeException>(() => rb[3] = 0);
        Assert.Equal(3, rb.Count);
    }

    [Fact]
    public void Clear_EmptiesBufferAndPreservesCapacity()
    {
        var rb = new RingBuffer<int>(3, OverflowPolicy.OverwriteOldest);
        rb.Push(1);
        rb.Push(2);
        rb.Push(3);
        rb.Push(4); // wrap once to ensure read head is non-zero

        rb.Clear();

        Assert.Equal(0, rb.Count);
        Assert.True(rb.IsEmpty);
        Assert.False(rb.IsFull);
        Assert.Equal(3, rb.Capacity);

        // Buffer is reusable.
        rb.Push(100);
        Assert.Equal(100, rb.Front);
        Assert.Equal(100, rb.Back);
        Assert.Equal(1, rb.Count);
    }

    [Fact]
    public void IsFull_ReportsTrueWhenAtCapacity()
    {
        var rb = new RingBuffer<int>(2);
        Assert.False(rb.IsFull);
        rb.Push(1);
        Assert.False(rb.IsFull);
        rb.Push(2);
        Assert.True(rb.IsFull);
        rb.Pop();
        Assert.False(rb.IsFull);
    }

    [Fact]
    public void OverwriteOldest_PushSinglePastCapacity_ReplacesFront()
    {
        var rb = new RingBuffer<int>(1, OverflowPolicy.OverwriteOldest);
        rb.Push(1);
        Assert.Equal(1, rb.Front);
        rb.Push(2);
        Assert.Equal(2, rb.Front);
        Assert.Equal(2, rb.Back);
        Assert.Equal(1, rb.Count);
    }

    [Fact]
    public void Push1000_OverwriteOldest_KeepsLastCapacityElementsInOrder()
    {
        var rb = new RingBuffer<int>(8, OverflowPolicy.OverwriteOldest);
        for (int i = 0; i < 1000; i++)
            rb.Push(i);

        Assert.Equal(8, rb.Count);
        for (int i = 0; i < 8; i++)
            Assert.Equal(992 + i, rb[i]);
    }
}
