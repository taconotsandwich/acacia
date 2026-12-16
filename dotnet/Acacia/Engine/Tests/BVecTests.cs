using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class BVecTests
{
    [Fact]
    public void BVec2_LayoutPropertiesAndEquality()
    {
        Assert.Equal(2, Unsafe.SizeOf<BVec2>());

        var a = new BVec2(true, false);
        var b = new BVec2(false, true);

        Assert.True(a.X);
        Assert.False(a.Y);
        Assert.True(a.Any);
        Assert.False(a.All);

        Assert.Equal(default, BVec2.False);
        Assert.False(BVec2.False.Any);
        Assert.False(BVec2.False.All);
        Assert.True(BVec2.True.Any);
        Assert.True(BVec2.True.All);

        Assert.True(a == new BVec2(true, false));
        Assert.True(a != b);
        Assert.False(a.Equals(b));
        Assert.Equal(a.GetHashCode(), new BVec2(true, false).GetHashCode());
        Assert.Equal("BVec2(True, False)", a.ToString());

        ReadOnlySpan<byte> raw = [2, 0];
        var fromNative = MemoryMarshal.Read<BVec2>(raw);
        Assert.Equal(a, fromNative);
        Assert.Equal(a.GetHashCode(), fromNative.GetHashCode());
    }

    [Fact]
    public void BVec3_LayoutPropertiesAndEquality()
    {
        Assert.Equal(3, Unsafe.SizeOf<BVec3>());

        var a = new BVec3(true, false, true);
        var b = new BVec3(false, true, false);

        Assert.True(a.X);
        Assert.False(a.Y);
        Assert.True(a.Z);
        Assert.True(a.Any);
        Assert.False(a.All);

        Assert.Equal(default, BVec3.False);
        Assert.False(BVec3.False.Any);
        Assert.False(BVec3.False.All);
        Assert.True(BVec3.True.Any);
        Assert.True(BVec3.True.All);

        Assert.True(a == new BVec3(true, false, true));
        Assert.True(a != b);
        Assert.False(a.Equals(b));
        Assert.Equal(a.GetHashCode(), new BVec3(true, false, true).GetHashCode());
        Assert.Equal("BVec3(True, False, True)", a.ToString());

        ReadOnlySpan<byte> raw = [7, 0, 255];
        var fromNative = MemoryMarshal.Read<BVec3>(raw);
        Assert.Equal(a, fromNative);
        Assert.Equal(a.GetHashCode(), fromNative.GetHashCode());
    }
}
