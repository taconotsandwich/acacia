using System.Reflection;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class ScriptRuntimeFieldMapTests
{
    [Fact]
    public void ExplicitFieldMapCandidatePrecedesAmbientProbes()
    {
        var path = Path.Combine(
            Path.GetTempPath(),
            "acacia-field-map-test",
            Guid.NewGuid().ToString("N"),
            "field_map.bin");

        ScriptRuntime.ClearFieldMapCandidatePaths();
        ScriptRuntime.AddFieldMapCandidatePath(path);

        var candidates = GetFieldMapCandidatePaths();

        Assert.NotEmpty(candidates);
        Assert.Equal(Path.GetFullPath(path), candidates[0]);
        ScriptRuntime.ClearFieldMapCandidatePaths();
    }

    private static string[] GetFieldMapCandidatePaths()
    {
        var method = typeof(ScriptRuntime).GetMethod(
            "GetFieldMapCandidatePaths",
            BindingFlags.Static | BindingFlags.NonPublic);

        Assert.NotNull(method);
        return Assert.IsType<string[]>(method.Invoke(null, null));
    }
}
