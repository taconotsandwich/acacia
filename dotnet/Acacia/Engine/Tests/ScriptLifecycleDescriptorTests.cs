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
            Array.Empty<ulong>());
        ScriptRuntime.ValidateScriptLifecycleDescriptor(
            7,
            1 << 2,
            (byte)ScriptLifecycleAccessMode.Declared,
            Array.Empty<ulong>(),
            new[] { 11UL, 7UL });
    }

    [Theory]
    [InlineData(0UL, 1, 0)]
    [InlineData(7UL, 0, 0)]
    [InlineData(7UL, 3, 0)]
    [InlineData(7UL, 1, 2)]
    public void Validation_rejects_invalid_identity_or_mode(
        ulong typeId,
        byte callbackBit,
        byte accessMode)
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            ScriptRuntime.ValidateScriptLifecycleDescriptor(
                typeId,
                callbackBit,
                accessMode,
                Array.Empty<ulong>(),
                Array.Empty<ulong>()));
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
                Array.Empty<ulong>()));
        Assert.Throws<ArgumentException>(() =>
            ScriptRuntime.ValidateScriptLifecycleDescriptor(
                7,
                1,
                (byte)ScriptLifecycleAccessMode.WorldExclusive,
                Array.Empty<ulong>(),
                new[] { 11UL, 7UL }));
        Assert.Throws<ArgumentException>(() =>
            ScriptRuntime.ValidateScriptLifecycleDescriptor(
                7,
                1,
                (byte)ScriptLifecycleAccessMode.Declared,
                Array.Empty<ulong>(),
                Array.Empty<ulong>()));
    }
}
