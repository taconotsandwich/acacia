using System.Globalization;
using System.Reflection;
using System.Reflection.Emit;
using System.Resources;
using System.Runtime.CompilerServices;
using System.Runtime.Loader;
using System.Text;
using Acacia.Engine.CompilerServices;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.Emit;
using Microsoft.CodeAnalysis.Text;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The gameplay assembly and its libraries come from the bytes of a build, and what the runtime
/// finds beside an assembly's file is found all the same: symbols, libraries, native libraries
/// and the resources of a language.
/// </summary>
public sealed class GameplayAssemblyLoadContextTests : IDisposable
{
    private const string NativeLibraryName = "acacia_beside_the_library";

    private readonly string _game = $"AcaciaGame{Guid.NewGuid():N}";
    private readonly string _library = $"AcaciaLibrary{Guid.NewGuid():N}";
    private readonly DirectoryInfo _directory = Directory.CreateTempSubdirectory("acacia-gameplay-build-");
    private readonly List<GameplayAssemblyLoader.GameplayAssemblyLoadContext> _loaded = new();

    public GameplayAssemblyLoadContextTests()
    {
        // As a build writes it. It names neither the native library nor the
        // resources, so nothing but their place leads to them.
        File.WriteAllText(
            PathOf(_game, "deps.json"),
            $$"""
            {
              "runtimeTarget": { "name": ".NETCoreApp,Version=v10.0" },
              "targets": {
                ".NETCoreApp,Version=v10.0": {
                  "{{_game}}/1.0.0": {
                    "dependencies": { "{{_library}}": "1.0.0" },
                    "runtime": { "{{_game}}.dll": {} }
                  },
                  "{{_library}}/1.0.0": { "runtime": { "{{_library}}.dll": {} } }
                }
              },
              "libraries": {
                "{{_game}}/1.0.0": { "type": "project", "serviceable": false, "sha512": "" },
                "{{_library}}/1.0.0": { "type": "project", "serviceable": false, "sha512": "" }
              }
            }
            """
        );
    }

    public void Dispose()
    {
        foreach (var context in _loaded)
            context.Unload();
        try
        {
            _directory.Delete(recursive: true);
        }
        catch (UnauthorizedAccessException)
        {
            // Windows keeps the file of a native library until its context is collected.
        }
    }

    [Fact]
    public void GameplayAssemblyLoaderPinsAcaciaEngineReferencesToHostAssembly()
    {
        var requested = new AssemblyName("Acacia.Engine, Version=999.0.0.0, Culture=neutral, PublicKeyToken=null");

        Assert.Same(
            typeof(ScriptRuntime).Assembly,
            GameplayAssemblyLoader.ResolveHostAssemblyOverrideForTesting(requested)
        );
    }

    [Fact]
    public void GameplayAssemblyLoaderNeverReusesCollectibleDependencies()
    {
        AssemblyBuilder collectible = AssemblyBuilder.DefineDynamicAssembly(
            new AssemblyName($"AcaciaCollectibleDependency{Guid.NewGuid():N}"),
            AssemblyBuilderAccess.RunAndCollect
        );
        _ = collectible.DefineDynamicModule("Main");

        Assert.True(collectible.IsCollectible);
        Assert.Null(GameplayAssemblyLoader.FindReusableLoadedAssemblyForTesting(collectible.GetName()));
        Assert.Same(
            typeof(ScriptRuntime).Assembly,
            GameplayAssemblyLoader.FindReusableLoadedAssemblyForTesting(typeof(ScriptRuntime).Assembly.GetName())
        );
    }

    /// <summary>
    /// A packaged player's entry assembly, reached through hostfxr, gets a load context of its
    /// own with its own engine copy. A game library loaded there is bound to that engine, so
    /// the gameplay context must load its own copy rather than share it.
    /// </summary>
    [Fact]
    public void GameplayAssemblyLoaderNeverReusesAnotherComponentsAssemblies()
    {
        string name = $"AcaciaComponentDependency{Guid.NewGuid():N}";
        Build(name, "public sealed class Marker { }");
        var context = new AssemblyLoadContext(name, isCollectible: false);
        Assembly component = context.LoadFromAssemblyPath(PathOf(name, "dll"));

        Assert.False(component.IsCollectible);
        Assert.Null(GameplayAssemblyLoader.FindReusableLoadedAssemblyForTesting(component.GetName()));
    }

    [Theory]
    [InlineData(DebugInformationFormat.PortablePdb)]
    [InlineData(DebugInformationFormat.Embedded)]
    public void AStackTraceNamesTheLineOfTheBuildThatRuns(DebugInformationFormat symbols)
    {
        const string source = "public static class Game { public static void Run() => throw new System.Exception(); }";

        Build(_game, source, symbols);
        var (running, before) = Load(running: null);
        Build(_game, "\n\n" + source, symbols);
        var (_, after) = Load(running);

        Assert.Equal(symbols == DebugInformationFormat.PortablePdb, File.Exists(PathOf(_game, "pdb")));
        Assert.Contains($"{_game}.cs:line 1", Failure(before), StringComparison.Ordinal);
        Assert.Contains($"{_game}.cs:line 3", Failure(after), StringComparison.Ordinal);
    }

    /// <summary>The code that runs may reach a library first when its files are of the next build.</summary>
    [Fact]
    public void ALibraryIsOfTheBuildOfItsGame()
    {
        BuildGameThatReturns("Library.Name()");
        Build(_library, "public static class Library { public static string Name() => \"before\"; }");
        var (running, before) = Load(running: null);
        Build(_library, "public static class Library { public static string Name() => \"after\"; }");
        var (_, after) = Load(running);

        Assert.Equal("before", Run(before));
        Assert.Equal("after", Run(after));
    }

    [Fact]
    public void ALibraryFindsTheNativeLibraryBesideIt()
    {
        string runtime = Path.GetDirectoryName(typeof(object).Assembly.Location)!;
        File.Copy(
            Path.Combine(runtime, NativeFileName("System.IO.Compression.Native")),
            Path.Combine(_directory.FullName, NativeFileName(NativeLibraryName))
        );
        BuildGameThatReturns("Library.Crc32().ToString()");
        Build(
            _library,
            $$"""
            public static unsafe class Library
            {
                [System.Runtime.InteropServices.DllImport("{{NativeLibraryName}}")]
                private static extern uint CompressionNative_Crc32(uint crc, byte* buffer, int length);

                public static uint Crc32()
                {
                    fixed (byte* text = "123456789"u8)
                        return CompressionNative_Crc32(0, text, 9);
                }
            }
            """
        );

        Assert.Equal(0xCBF43926.ToString(CultureInfo.InvariantCulture), Run(Load(running: null).Game));
    }

    [Fact]
    public void ALibraryAnswersInTheLanguagesOfItsBuild()
    {
        BuildGameThatReturns("Library.Greeting()");
        BuildLibraryThatGreets("Hallo");
        var (running, before) = Load(running: null);
        BuildLibraryThatGreets("Servus");
        var (_, after) = Load(running);

        Assert.Equal("Hallo", Run(before));
        Assert.Equal("Servus", Run(after));
    }

    /// <summary>A reload can read the files while a build writes them.</summary>
    [Fact]
    public void AReloadRefusesAnAssemblyWithTheSymbolsOfAnotherBuild()
    {
        const string source = "public static class Game { }";
        Build(_game, source);
        var (running, _) = Load(running: null);
        byte[] symbols = File.ReadAllBytes(PathOf(_game, "pdb"));
        Build(_game, source + "\npublic static class Added { }");
        byte[] added = File.ReadAllBytes(PathOf(_game, "pdb"));

        foreach (byte[] unfinished in new[] { symbols, added[..(added.Length / 2)], Array.Empty<byte>() })
        {
            File.WriteAllBytes(PathOf(_game, "pdb"), unfinished);
            var error = Assert.Throws<InvalidDataException>(() => Load(running));
            Assert.Contains(PathOf(_game, "dll"), error.Message, StringComparison.Ordinal);
        }

        File.WriteAllBytes(PathOf(_game, "pdb"), added);
        Assert.NotNull(Load(running).Game.GetType("Added"));
    }

    /// <summary>No build of the game makes the symbols of a library fit that came without its own.</summary>
    [Fact]
    public void ALibraryThatCameWithOtherSymbolsStopsNoReload()
    {
        BuildGameThatReturns("Library.Name()");
        Build(_library, "public static class Library { public static string Name() => \"library\"; }");
        File.Copy(PathOf(_game, "pdb"), PathOf(_library, "pdb"), overwrite: true);

        var (running, _) = Load(running: null);
        var (reloaded, game) = Load(running);

        Assert.Equal("library", Run(game));
        Assert.Equal(PathOf(_library, "dll"), Assert.Single(reloaded.MismatchedSymbols).Value);
    }

    [Fact]
    public void ABuildLeavesMemoryAfterItsUnload()
    {
        BuildGameThatReturns("Library.Greeting() + new System.Diagnostics.StackFrame(true).GetFileLineNumber()");
        BuildLibraryThatGreets("Hallo");

        WeakReference build = RunAndUnload();

        // An unload ends when the last finalizer of its context has run, and one collection
        // finds what the finalizers of the one before let go.
        for (int i = 0; i < 10; i++)
        {
            GC.Collect();
            GC.WaitForPendingFinalizers();
        }
        Assert.False(build.IsAlive);
    }

    /// <summary>In a method of its own, whose end leaves no local that holds the build.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    private WeakReference RunAndUnload()
    {
        var (context, game) = GameplayAssemblyLoader.LoadBuild(PathOf(_game, "dll"), running: null);
        Assert.Equal("Hallo1", Run(game));
        context.Unload();
        return new WeakReference(context);
    }

    private string PathOf(string assembly, string extension) =>
        Path.Combine(_directory.FullName, $"{assembly}.{extension}");

    private static string NativeFileName(string name) =>
        OperatingSystem.IsWindows() ? $"{name}.dll"
        : OperatingSystem.IsMacOS() ? $"lib{name}.dylib"
        : $"lib{name}.so";

    private (GameplayAssemblyLoader.GameplayAssemblyLoadContext Context, Assembly Game) Load(
        GameplayAssemblyLoader.GameplayAssemblyLoadContext? running
    )
    {
        var build = GameplayAssemblyLoader.LoadBuild(PathOf(_game, "dll"), running);
        _loaded.Add(build.Context);
        return build;
    }

    private static string? Run(Assembly game) =>
        (string?)game.GetType("Game", throwOnError: true)!.GetMethod("Run")!.Invoke(null, null);

    private static string Failure(Assembly game) =>
        Assert.Throws<TargetInvocationException>(() => Run(game)).InnerException!.StackTrace!;

    /// <summary>Builds the game against a library with every member the tests give it.</summary>
    private void BuildGameThatReturns(string value)
    {
        Build(
            _library,
            """
            public static class Library
            {
                public static string Name() => null;
                public static uint Crc32() => 0;
                public static string Greeting() => null;
            }
            """
        );
        Build(
            _game,
            $"public static class Game {{ public static string Run() => {value}; }}",
            references: MetadataReference.CreateFromFile(PathOf(_library, "dll"))
        );
    }

    private void BuildLibraryThatGreets(string german)
    {
        Build(
            _library,
            """
            public static class Library
            {
                public static string Greeting() =>
                    new System.Resources.ResourceManager("Words", typeof(Library).Assembly).GetString(
                        "Greeting",
                        System.Globalization.CultureInfo.GetCultureInfo("de")
                    );
            }
            """,
            resource: ("Words.resources", "Hello")
        );
        Build(
            _library + ".resources",
            "[assembly: System.Reflection.AssemblyCulture(\"de\")]",
            directory: Directory.CreateDirectory(Path.Combine(_directory.FullName, "de")).FullName,
            resource: ("Words.de.resources", german)
        );
    }

    /// <summary>Compiles an assembly and gives the game its files as new ones, as a build does.</summary>
    private void Build(
        string name,
        string source,
        DebugInformationFormat symbols = DebugInformationFormat.PortablePdb,
        string? directory = null,
        (string Name, string Greeting)? resource = null,
        params MetadataReference[] references
    )
    {
        var compilation = CSharpCompilation.Create(
            name,
            new[] { CSharpSyntaxTree.ParseText(SourceText.From(source, Encoding.UTF8), path: $"{name}.cs") },
            TrustedPlatformReferences.Framework.AsEnumerable<MetadataReference>().Concat(references),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary, allowUnsafe: true)
        );
        using var image = new MemoryStream();
        using MemoryStream? pdb = symbols == DebugInformationFormat.PortablePdb ? new MemoryStream() : null;
        EmitResult result = compilation.Emit(
            image,
            pdb,
            manifestResources: resource is { } text ? new[] { Words(text.Name, text.Greeting) } : null,
            options: new EmitOptions(debugInformationFormat: symbols, pdbFilePath: $"{name}.pdb"),
            cancellationToken: TestContext.Current.CancellationToken
        );
        Assert.True(result.Success, string.Join(System.Environment.NewLine, result.Diagnostics));

        string path = Path.Combine(directory ?? _directory.FullName, name);
        File.WriteAllBytes(path + ".dll", image.ToArray());
        if (pdb is not null)
            File.WriteAllBytes(path + ".pdb", pdb.ToArray());
    }

    private static ResourceDescription Words(string name, string greeting)
    {
        using var words = new MemoryStream();
        using (var writer = new ResourceWriter(words))
            writer.AddResource("Greeting", greeting);
        byte[] bytes = words.ToArray();
        return new ResourceDescription(name, () => new MemoryStream(bytes), isPublic: true);
    }
}
