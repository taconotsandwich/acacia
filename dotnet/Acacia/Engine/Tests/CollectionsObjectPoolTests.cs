using Acacia.Engine.Collections;
using Xunit;

namespace Acacia.Engine.Tests;

public class CollectionsObjectPoolTests
{
    private static ObjectPool<int> Numbered(int maxSize, List<int>? made = null)
    {
        int next = 0;
        return new ObjectPool<int>(
            () =>
            {
                made?.Add(next);
                return next++;
            },
            maxSize
        );
    }

    private static (int All, int Active, int Inactive) Counts<T>(ObjectPool<T> pool) =>
        (pool.CountAll, pool.CountActive, pool.CountInactive);

    [Fact]
    public void Constructor_RefusesAMissingFactoryOrAMaxSizeBelowOne()
    {
        Assert.Throws<ArgumentNullException>(() => new ObjectPool<int>(null!, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => Numbered(0));
        Assert.Throws<ArgumentOutOfRangeException>(() => Numbered(-1));
    }

    [Fact]
    public void NewPool_IsEmptyAndMakesNothingUntilAsked()
    {
        var made = new List<int>();
        ObjectPool<int> pool = Numbered(3, made);

        Assert.Equal((0, 0, 0), Counts(pool));
        Assert.Equal(3, pool.MaxSize);
        Assert.Empty(made);
    }

    [Fact]
    public void Get_ReusesTheMostRecentlyReleasedValueBeforeMakingOne()
    {
        var made = new List<int>();
        ObjectPool<int> pool = Numbered(4, made);

        (int first, int second) = (pool.Get(), pool.Get());
        Assert.Equal((0, 1), (first, second));
        Assert.Equal((2, 2, 0), Counts(pool));

        pool.Release(first);
        pool.Release(second);
        Assert.Equal((2, 0, 2), Counts(pool));

        Assert.Equal([1, 0, 2], [pool.Get(), pool.Get(), pool.Get()]);
        Assert.Equal([0, 1, 2], made);
        Assert.Equal((3, 3, 0), Counts(pool));
    }

    [Fact]
    public void Hooks_RunOnEveryValueHandedOutAndTakenBack()
    {
        var got = new List<int>();
        var released = new List<int>();
        ObjectPool<int> pool = Numbered(2);
        pool.OnGet = got.Add;
        pool.OnRelease = released.Add;

        int value = pool.Get();
        pool.Release(value);
        Assert.Equal(value, pool.Get());

        Assert.Equal([0, 0], got);
        Assert.Equal([0], released);
    }

    [Fact]
    public void Release_PastTheMaxSizeDestroysTheValue()
    {
        var released = new List<int>();
        var destroyed = new List<int>();
        ObjectPool<int> pool = Numbered(2);
        pool.OnRelease = released.Add;
        pool.OnDestroy = destroyed.Add;

        int[] values = [pool.Get(), pool.Get(), pool.Get()];
        foreach (int value in values)
            pool.Release(value);

        Assert.Equal([0, 1, 2], released);
        Assert.Equal([2], destroyed);
        Assert.Equal((2, 0, 2), Counts(pool));
    }

    [Fact]
    public void Release_RefusesAValueWhenNothingIsOut()
    {
        var released = new List<int>();
        ObjectPool<int> pool = Numbered(2);
        pool.OnRelease = released.Add;

        Assert.Throws<InvalidOperationException>(() => pool.Release(7));
        pool.Release(pool.Get());
        Assert.Throws<InvalidOperationException>(() => pool.Release(8));

        Assert.Equal([0], released);
        Assert.Equal((1, 0, 1), Counts(pool));
    }

    [Fact]
    public void Release_RefusesAnObjectThePoolAlreadyHolds()
    {
        var pool = new ObjectPool<object>(() => new object(), 4);
        object first = pool.Get();
        object second = pool.Get();
        pool.Release(first);

        Assert.Throws<InvalidOperationException>(() => pool.Release(first));
        Assert.Equal((2, 1, 1), Counts(pool));
        pool.Release(second);
        Assert.Same(second, pool.Get());
        Assert.Same(first, pool.Get());
    }

    [Fact]
    public void Clear_DestroysTheReleasedValuesAndKeepsTheOnesOut()
    {
        var made = new List<int>();
        var destroyed = new List<int>();
        ObjectPool<int> pool = Numbered(4, made);
        pool.OnDestroy = destroyed.Add;

        int[] values = [pool.Get(), pool.Get(), pool.Get()];
        pool.Release(values[0]);
        pool.Release(values[1]);
        pool.Clear();

        Assert.Equal([0, 1], destroyed);
        Assert.Equal((1, 1, 0), Counts(pool));
        pool.Release(values[2]);
        Assert.Equal(2, pool.Get());
        Assert.Equal(3, pool.Get());
        Assert.Equal([0, 1, 2, 3], made);
    }
}
