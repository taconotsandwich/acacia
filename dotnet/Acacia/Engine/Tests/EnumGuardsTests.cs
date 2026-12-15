using System.Runtime.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

public class EnumGuardsTests
{
    [Fact]
    public void IsDefinedAnswersAsEnumIsDefinedForEveryDeclaredValue()
    {
        foreach (TagQueryMode mode in Enum.GetValues<TagQueryMode>())
            Assert.Equal(Enum.IsDefined(mode), EnumGuards.IsDefined(mode));
        foreach (FfiAudioPlayOptionFlags flags in Enum.GetValues<FfiAudioPlayOptionFlags>())
            Assert.Equal(Enum.IsDefined(flags), EnumGuards.IsDefined(flags));
    }

    [Fact]
    public void IsDefinedRejectsAnUndefinedValueAsEnumIsDefinedDoes()
    {
        var undefined = (TagQueryMode)byte.MaxValue;

        Assert.False(Enum.IsDefined(undefined));
        Assert.False(EnumGuards.IsDefined(undefined));
    }

    [Fact]
    public void IsDefinedRejectsACombinedFlagValueAsEnumIsDefinedDoes()
    {
        var combined = FfiAudioPlayOptionFlags.Bus | FfiAudioPlayOptionFlags.Volume;

        Assert.False(Enum.IsDefined(combined));
        Assert.False(EnumGuards.IsDefined(combined));
    }

    [Fact]
    public void TryGetDeclaredTakesOnlyADeclaredName()
    {
        Assert.True(EnumGuards.TryGetDeclared("All", out TagQueryMode mode));
        Assert.Equal(TagQueryMode.All, mode);
        foreach (string other in new[] { "all", "1", "Any, All", "" })
        {
            Assert.False(EnumGuards.TryGetDeclared(other, out TagQueryMode none));
            Assert.Equal(default, none);
        }
    }

    [Fact]
    public void AConvertedEntryPointAllocatesTheSameRightAfterAGarbageCollection()
    {
        string[] names = [];
        for (int warm = 0; warm < 8; warm++)
            _ = new TagQuery(names, TagQueryMode.All, TagMatch.Descendants);

        long before = GC.GetAllocatedBytesForCurrentThread();
        _ = new TagQuery(names, TagQueryMode.All, TagMatch.Descendants);
        long steady = GC.GetAllocatedBytesForCurrentThread() - before;
        GC.Collect();
        GC.WaitForPendingFinalizers();
        // When a collectible AssemblyLoadContext unloads during GC.Collect(), CoreCLR flushes its
        // process-wide CastHelpers table to a sentinel and reallocates it on the first interface
        // check afterward. Re-seed that unrelated runtime cache before measuring TagQuery so the
        // assertion measures only TagQuery and its enum checks.
        _ = PrimeRuntimeCastCache(Array.Empty<int>());
        before = GC.GetAllocatedBytesForCurrentThread();
        _ = new TagQuery(names, TagQueryMode.All, TagMatch.Descendants);
        long afterCollection = GC.GetAllocatedBytesForCurrentThread() - before;

        Assert.Equal(steady, afterCollection);
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static bool PrimeRuntimeCastCache(object value) => value is ICollection<int>;
}
