using System.Numerics;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class Vector3IntTests
{
    [Fact]
    public void ArithmeticAndEquality()
    {
        var a = new Vector3Int(1, -2, 3);
        var b = new Vector3Int(4, 5, -6);

        Assert.Equal(new Vector3Int(5, 3, -3), a + b);
        Assert.Equal(new Vector3Int(-3, -7, 9), a - b);
        Assert.Equal(new Vector3Int(-1, 2, -3), -a);
        Assert.Equal(new Vector3Int(2, -4, 6), a * 2);
        Assert.Equal(new Vector3Int(1, -2, -6), Vector3Int.Min(a, b));
        Assert.Equal(new Vector3Int(4, 5, 3), Vector3Int.Max(a, b));

        Assert.Equal(new Vector3Int(0, 0, 0), Vector3Int.Zero);
        Assert.Equal(new Vector3Int(1, 1, 1), Vector3Int.One);
        Assert.Equal(new Vector3Int(0, 1, 0), Vector3Int.Up);
        Assert.Equal(new Vector3Int(1, 0, 0), Vector3Int.Right);
        Assert.Equal(new Vector3Int(0, 0, 1), Vector3Int.Forward);

        Assert.Equal(new Vector3Int(-1, 2, -3), Vector3Int.FloorToInt(new Vector3(-0.5f, 2.9f, -2.1f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => Vector3Int.FloorToInt(new Vector3(float.NaN, 0f, 0f)));
        Assert.Equal(new Vector3(1f, -2f, 3f), a.ToVector3());

        Assert.True(a == new Vector3Int(1, -2, 3));
        Assert.True(a != b);
        Assert.False(a.Equals(b));
        Assert.Equal(a.GetHashCode(), new Vector3Int(1, -2, 3).GetHashCode());
        Assert.Equal("Vector3Int(1, -2, 3)", a.ToString());
    }
}
