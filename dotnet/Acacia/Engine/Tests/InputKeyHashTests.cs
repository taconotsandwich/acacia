using System.IO.Hashing;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class InputKeyHashTests
{
    [Fact]
    public void MatchesXxHash64AcrossEveryTailLength()
    {
        var bytes = new byte[100];
        for (int index = 0; index < bytes.Length; index++)
            bytes[index] = (byte)(index * 31 + 7);

        for (int length = 0; length <= bytes.Length; length++)
        {
            ReadOnlySpan<byte> data = bytes.AsSpan(0, length);
            Assert.Equal(XxHash64.HashToUInt64(data), InputKeyHash.Of(data));
        }
    }

    [Fact]
    public void HashesTheKeyAsUtf8()
    {
        Assert.Equal(XxHash64.HashToUInt64("Gameplay/Jump"u8), InputKeyHash.Of("Gameplay/Jump"));
        Assert.Equal(XxHash64.HashToUInt64("Gamepad"u8), ControlScheme.FromName("Gamepad").Id);
    }
}
