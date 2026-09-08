using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

internal static class SurfaceTests
{
    public static void Run()
    {
        const string source = """
            namespace Fixture;
            public partial class Settings
            {
                public int Always;
            #if WINDOW
                public int Width;
                public void Open() { }
            #endif
            }
            partial class Settings { public int FromAnotherPart; }
            #if WINDOW
            public class Window<T> { public class Child { } }
            #endif
            public record Position(int X);
            public record Named<T>(T Id);
            public record Child(string Id, int Value) : Named<string>(Id);
            public interface IService { int Value { get; } }
            """;
        SourceSurface full = SourceSurface.Parse(source, "WINDOW");
        SourceSurface narrow = SourceSurface.Parse(source);
        string directory = Path.Combine(Path.GetTempPath(), $"acacia-surface-{Guid.NewGuid():N}");
        Directory.CreateDirectory(directory);
        try
        {
            string defines = Path.Combine(directory, "defines");
            File.WriteAllText(defines, "DEBUG\nWINDOW;RENDER\n");
            Require(SurfaceInput.ReadDefines(defines).SequenceEqual(["DEBUG", "WINDOW", "RENDER"]),
                "MSBuild escaped semicolon define lists");
            AssemblySurface wideAssembly = Compile(source, ["WINDOW"], directory, "Wide");
            AssemblySurface narrowAssembly = Compile(source, [], directory, "Narrow");
            Require(SurfaceComparison.Compare(full, full, wideAssembly).Count == 0, "full surface");
            Require(SurfaceComparison.Compare(full, narrow, narrowAssembly).Count == 0, "narrow surface");
            List<string> leaked = SurfaceComparison.Compare(full, narrow, wideAssembly);
            Require(leaked.Any(f => f.Contains("Settings.Width", StringComparison.Ordinal)), "leaked field");
            Require(leaked.Any(f => f.Contains("Window`1+Child", StringComparison.Ordinal)), "leaked nested generic type");
            List<string> missing = SurfaceComparison.Compare(full, full, narrowAssembly);
            Require(missing.Any(f => f.Contains("Settings.Open", StringComparison.Ordinal)), "missing method");
            Require(missing.Any(f => f.Contains("Window`1", StringComparison.Ordinal)), "missing type");
            const string woven = "namespace Fixture; public class Settings { public int Always { get; set; } }";
            SourceSurface field = SourceSurface.Parse("namespace Fixture; public class Settings { public int Always; }");
            Require(SurfaceComparison.Compare(field, field, Compile(woven, [], directory, "Woven")).Count == 0,
                "field-to-property weaving");
        }
        finally { Directory.Delete(directory, recursive: true); }
        Console.WriteLine("Managed package surface regression checks passed.");
    }

    private static AssemblySurface Compile(string source, string[] defines, string directory, string name)
    {
        string references = (string?)AppContext.GetData("TRUSTED_PLATFORM_ASSEMBLIES")
            ?? throw new InvalidOperationException("Missing platform references.");
        CSharpCompilation compilation = CSharpCompilation.Create(name,
            [CSharpSyntaxTree.ParseText(source, new CSharpParseOptions(preprocessorSymbols: defines))],
            references.Split(Path.PathSeparator).Select(path => MetadataReference.CreateFromFile(path)),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));
        string path = Path.Combine(directory, name + ".dll");
        var result = compilation.Emit(path);
        Require(result.Success, string.Join("; ", result.Diagnostics.Select(d => d.ToString())));
        return AssemblySurface.Read(path);
    }

    private static void Require(bool condition, string message)
    {
        if (!condition) throw new InvalidOperationException($"Surface regression: {message}");
    }
}
