using System.Runtime.InteropServices;
using Acacia.Weaver.Passes;
using Mono.Cecil;
using Mono.Cecil.Cil;
using Xunit;

namespace Acacia.Weaver.Tests;

public sealed class ImportSafetyTests
{
    private const string PlayerFqn =
        "Acacia.Weaver.TestFixtures.ImportedPlayerController";

    private static string FixtureDll =>
        Path.Combine(AppContext.BaseDirectory, "TestFixtures.dll");

    private static string FixturePdb =>
        Path.Combine(AppContext.BaseDirectory, "TestFixtures.pdb");

    private static IReadOnlyList<string> ReferencePaths => new[]
    {
        Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
        Path.Combine(RuntimeEnvironment.GetRuntimeDirectory(), "System.Private.CoreLib.dll"),
    };

    [Fact]
    public void Weave_rejects_a_marker_from_a_different_weaver_version()
    {
        var dll = StageFixture();
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        RewriteMarkerVersion(dll, Weaver.Version - 1);

        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));

        Assert.Contains($"version {Weaver.Version - 1}", error.Message);
        Assert.Contains($"version {Weaver.Version}", error.Message);
    }

    [Fact]
    public void Import_rejects_serialized_fields_instead_of_shipping_facade_only_support()
    {
        var dll = StageFixtureWithSerializedField();

        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true)));

        Assert.Contains("ACACIAIMPORT001", error.Message);
        Assert.Contains("UnsupportedState", error.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Import_batch_reweaves_a_stale_marker_in_the_current_version_cache()
    {
        var staged = StageFixture();
        var cacheDir = TempDirectory("acacia-import-stale-");
        var originalsOut = Path.Combine(cacheDir, "originals.txt");
        var wovensOut = Path.Combine(cacheDir, "wovens.txt");
        var options = new ImportBatchOptions(
            new[] { staged }, ReferencePaths, cacheDir, originalsOut, wovensOut);

        ImportBatch.Run(options);
        var woven = Assert.Single(NonEmptyLines(wovensOut));
        Assert.Contains(
            $"v{Weaver.Version}-",
            Path.GetFileName(Path.GetDirectoryName(woven)!));
        RewriteMarkerVersion(woven, Weaver.Version - 1);

        ImportBatch.Run(options);

        Assert.Equal(Weaver.Version, Weaver.Inspect(woven));
        Assert.Equal(woven, Assert.Single(NonEmptyLines(wovensOut)));
    }

    [Fact]
    public void Import_batch_validates_an_unmarked_script_assembly_with_an_existing_facade()
    {
        var staged = StageFixtureWithSerializedField(addExistingFacade: true);
        var cacheDir = TempDirectory("acacia-import-existing-facade-");
        var originalsOut = Path.Combine(cacheDir, "originals.txt");
        var wovensOut = Path.Combine(cacheDir, "wovens.txt");

        var error = Assert.Throws<WeaverException>(() => ImportBatch.Run(
            new ImportBatchOptions(
                new[] { staged }, ReferencePaths, cacheDir, originalsOut, wovensOut)));

        Assert.Contains("ACACIAIMPORT001", error.Message);
        Assert.Contains("UnsupportedState", error.Message);
        Assert.Null(Weaver.Inspect(staged));
    }

    [Fact]
    public void Import_batch_preserves_fieldless_existing_facade_registration()
    {
        var staged = StageFixtureWithExistingFacade();
        var cacheDir = TempDirectory("acacia-import-fieldless-facade-");
        var originalsOut = Path.Combine(cacheDir, "originals.txt");
        var wovensOut = Path.Combine(cacheDir, "wovens.txt");

        ImportBatch.Run(new ImportBatchOptions(
            new[] { staged }, ReferencePaths, cacheDir, originalsOut, wovensOut));

        var woven = Assert.Single(NonEmptyLines(wovensOut));
        Assert.Equal(Weaver.Version, Weaver.Inspect(woven));
        using var assembly = AssemblyDefinition.ReadAssembly(woven);
        var facade = Assert.Single(
            assembly.MainModule.Types, t => t.Name == ImportFacadeNaming.TypeName);
        Assert.Contains(facade.Methods, m => m.Name == "RegistrationSentinel");
    }

    private static string StageFixture()
    {
        var dir = TempDirectory("acacia-import-safety-");
        var dll = Path.Combine(dir, "TestFixtures.dll");
        File.Copy(FixtureDll, dll);
        if (File.Exists(FixturePdb))
        {
            File.Copy(FixturePdb, Path.Combine(dir, "TestFixtures.pdb"));
        }
        return dll;
    }

    private static string StageFixtureWithSerializedField(bool addExistingFacade = false)
    {
        var dll = StageFixture();
        RewriteStagedImportFixture(
            dll, addSerializedField: true, addExistingFacade: addExistingFacade);
        return dll;
    }

    private static string StageFixtureWithExistingFacade()
    {
        var dll = StageFixture();
        RewriteStagedImportFixture(
            dll, addSerializedField: false, addExistingFacade: true);
        return dll;
    }

    private static void RewriteStagedImportFixture(
        string dll, bool addSerializedField, bool addExistingFacade)
    {
        using var assembly = AssemblyDefinition.ReadAssembly(
            dll, new ReaderParameters { InMemory = true });
        var module = assembly.MainModule;

        if (addSerializedField)
        {
            var script = module.Types.Single(t => t.FullName == PlayerFqn);
            script.Fields.Add(new FieldDefinition(
                "UnsupportedState", FieldAttributes.Public, module.TypeSystem.Int32));
        }

        if (addExistingFacade)
        {
            var facade = new TypeDefinition(
                ImportFacadeNaming.Namespace(module.Assembly.Name.Name),
                ImportFacadeNaming.TypeName,
                TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed |
                TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
                module.TypeSystem.Object);
            var sentinel = new MethodDefinition(
                "RegistrationSentinel",
                MethodAttributes.Public | MethodAttributes.Static,
                module.TypeSystem.Void);
            sentinel.Body.GetILProcessor().Emit(OpCodes.Ret);
            facade.Methods.Add(sentinel);
            module.Types.Add(facade);
        }

        File.Delete(Path.ChangeExtension(dll, ".pdb"));
        assembly.Write(dll);
    }

    private static void RewriteMarkerVersion(string dll, int version)
    {
        using var assembly = AssemblyDefinition.ReadAssembly(
            dll, new ReaderParameters { InMemory = true });
        var marker = assembly.CustomAttributes.Single(
            a => a.AttributeType.FullName == MarkerPass.MarkerFullName);
        marker.ConstructorArguments[0] = new CustomAttributeArgument(
            marker.ConstructorArguments[0].Type, version);

        File.Delete(Path.ChangeExtension(dll, ".pdb"));
        assembly.Write(dll);
    }

    private static string TempDirectory(string prefix)
    {
        var path = Path.Combine(
            Path.GetTempPath(), prefix + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(path);
        return path;
    }

    private static IReadOnlyList<string> NonEmptyLines(string path) =>
        File.ReadAllLines(path).Where(line => line.Length > 0).ToArray();
}
