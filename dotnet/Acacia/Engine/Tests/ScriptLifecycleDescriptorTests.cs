using Xunit;

namespace Acacia.Engine.Tests;

public sealed class ScriptLifecycleDescriptorTests
{
    [Fact]
    public void Validation_accepts_fallback_and_declared_key_pairs()
    {
        ScriptRuntime.ValidateScriptLifecycleDescriptor(
            7,
            1 << 2,
            (byte)ScriptLifecycleAccessMode.WorldExclusive,
            Array.Empty<ulong>(),
            Array.Empty<ulong>()
        );
        ScriptRuntime.ValidateScriptLifecycleDescriptor(
            7,
            1 << 2,
            (byte)ScriptLifecycleAccessMode.Declared,
            Array.Empty<ulong>(),
            new[] { 11UL, 7UL }
        );
    }

    [Theory]
    [InlineData(1 << 8)]
    [InlineData(1 << 15)]
    public void Validation_accepts_single_callback_bits_above_the_first_byte(ushort callbackBit)
    {
        // The callback bit is sixteen bits wide. C# promotes both operands of
        // the power-of-two guard to int, so a lone high bit must still pass and
        // a pair of them must still fail; a byte-typed parameter would not even
        // be able to carry these values.
        ScriptRuntime.ValidateScriptLifecycleDescriptor(
            7,
            callbackBit,
            (byte)ScriptLifecycleAccessMode.WorldExclusive,
            Array.Empty<ulong>(),
            Array.Empty<ulong>()
        );
    }

    [Fact]
    public void Validation_rejects_multiple_callback_bits_above_the_first_byte()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            ScriptRuntime.ValidateScriptLifecycleDescriptor(
                7,
                (1 << 8) | (1 << 9),
                (byte)ScriptLifecycleAccessMode.WorldExclusive,
                Array.Empty<ulong>(),
                Array.Empty<ulong>()
            )
        );
    }

    [Theory]
    [InlineData(0UL, 1, 0)]
    [InlineData(7UL, 0, 0)]
    [InlineData(7UL, 3, 0)]
    [InlineData(7UL, 1, 2)]
    public void Validation_rejects_invalid_identity_or_mode(ulong typeId, ushort callbackBit, byte accessMode)
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            ScriptRuntime.ValidateScriptLifecycleDescriptor(
                typeId,
                callbackBit,
                accessMode,
                Array.Empty<ulong>(),
                Array.Empty<ulong>()
            )
        );
    }

    [Fact]
    public void Validation_rejects_malformed_access_sets()
    {
        Assert.Throws<ArgumentException>(() =>
            ScriptRuntime.ValidateScriptLifecycleDescriptor(
                7,
                1,
                (byte)ScriptLifecycleAccessMode.Declared,
                new[] { 1UL },
                Array.Empty<ulong>()
            )
        );
        Assert.Throws<ArgumentException>(() =>
            ScriptRuntime.ValidateScriptLifecycleDescriptor(
                7,
                1,
                (byte)ScriptLifecycleAccessMode.WorldExclusive,
                Array.Empty<ulong>(),
                new[] { 11UL, 7UL }
            )
        );
        Assert.Throws<ArgumentException>(() =>
            ScriptRuntime.ValidateScriptLifecycleDescriptor(
                7,
                1,
                (byte)ScriptLifecycleAccessMode.Declared,
                Array.Empty<ulong>(),
                Array.Empty<ulong>()
            )
        );
    }
}
