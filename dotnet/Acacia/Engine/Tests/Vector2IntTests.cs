using System.Numerics;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class Vector2IntTests
{
    [Fact]
    public void ArithmeticAndEquality()
    {
        var a = new Vector2Int(1, -2);
        var b = new Vector2Int(4, 5);

        Assert.Equal(new Vector2Int(5, 3), a + b);
        Assert.Equal(new Vector2Int(-3, -7), a - b);
        Assert.Equal(new Vector2Int(-1, 2), -a);
        Assert.Equal(new Vector2Int(2, -4), a * 2);
        Assert.Equal(new Vector2Int(1, -2), Vector2Int.Min(a, b));
        Assert.Equal(new Vector2Int(4, 5), Vector2Int.Max(a, b));
        Assert.Equal(new Vector2Int(1, 5), Vector2Int.Min(new Vector2Int(1, 9), new Vector2Int(3, 5)));
        Assert.Equal(new Vector2Int(3, 9), Vector2Int.Max(new Vector2Int(1, 9), new Vector2Int(3, 5)));

        Assert.Equal(new Vector2Int(0, 0), Vector2Int.Zero);
        Assert.Equal(new Vector2Int(1, 1), Vector2Int.One);
        Assert.Equal(new Vector2Int(0, 1), Vector2Int.Up);
        Assert.Equal(new Vector2Int(1, 0), Vector2Int.Right);

        Assert.Equal(new Vector2Int(-1, 2), Vector2Int.FloorToInt(new Vector2(-0.5f, 2.9f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => Vector2Int.FloorToInt(new Vector2(0f, float.NaN)));
        Assert.Equal(new Vector2(1f, -2f), a.ToVector2());

        Assert.True(a == new Vector2Int(1, -2));
        Assert.True(a != b);
        Assert.Equal("Vector2Int(1, -2)", a.ToString());
    }
}
