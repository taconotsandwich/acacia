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

    [Fact]
    public void ExplicitFieldMapCandidateIsSharedThroughProcessEnvironment()
    {
        var path = Path.Combine(
            Path.GetTempPath(),
            "acacia-field-map-test",
            Guid.NewGuid().ToString("N"),
            "field_map.bin");

        ScriptRuntime.ClearFieldMapCandidatePaths();
        ScriptRuntime.AddFieldMapCandidatePath(path);
        var fullPath = Path.GetFullPath(path);

        Assert.Equal(fullPath, Environment.GetEnvironmentVariable("ACACIA_MANAGED_FIELD_MAP_PATH"));
        Assert.Equal(fullPath, GetFieldMapCandidatePaths()[0]);

        ScriptRuntime.ClearFieldMapCandidatePaths();
        Assert.Null(Environment.GetEnvironmentVariable("ACACIA_MANAGED_FIELD_MAP_PATH"));
    }

#if ACACIA_EDITOR
    [Fact]
    public void GameplayAssemblyLoaderPinsAcaciaEngineReferencesToHostAssembly()
    {
        var requested = new AssemblyName("Acacia.Engine, Version=999.0.0.0, Culture=neutral, PublicKeyToken=null");

        Assert.Same(
            typeof(ScriptRuntime).Assembly,
            GameplayAssemblyLoader.ResolveHostAssemblyOverrideForTesting(requested));
    }
#endif

    private static string[] GetFieldMapCandidatePaths()
    {
        var method = typeof(ScriptRuntime).GetMethod(
            "GetFieldMapCandidatePaths",
            BindingFlags.Static | BindingFlags.NonPublic);

        Assert.NotNull(method);
        return Assert.IsType<string[]>(method.Invoke(null, null));
    }
}
