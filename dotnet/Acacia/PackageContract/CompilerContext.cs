using System.Collections.Immutable;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Runtime.Loader;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.Diagnostics;

namespace Acacia.PackageContract;

internal static class CompilerContext
{
    private static readonly AnalyzerLoader Loader = new();
    private static readonly Lazy<ISourceGenerator[]> SdkGenerators = new(LoadSdkGenerators);

    public static (CSharpCompilation Compilation, ImmutableArray<Diagnostic> Diagnostics) Bind(
        IEnumerable<SourceConditions> sources,
        IReadOnlyDictionary<string, bool> context
    )
    {
        string[] defines = context
            .Where(pair => pair.Value)
            .Select(pair => pair.Key)
            .Append("ACACIA_ENGINE_PACKAGE_FILTERED")
            .ToArray();
        CSharpParseOptions parse = new(LanguageVersion.Preview, preprocessorSymbols: defines);
        IEnumerable<SyntaxTree> trees = sources.Select(source =>
            CSharpSyntaxTree.ParseText(source.Text, parse, source.Path)
        );
        SyntaxTree implicitUsings = CSharpSyntaxTree.ParseText(
            """
            global using System;
            global using System.Collections.Generic;
            global using System.IO;
            global using System.Linq;
            global using System.Net.Http;
            global using System.Threading;
            global using System.Threading.Tasks;
            """,
            parse,
            "<implicit-usings>"
        );
        string runtime = RuntimeEnvironment.GetRuntimeDirectory();
        IEnumerable<string> framework = ((string)AppContext.GetData("TRUSTED_PLATFORM_ASSEMBLIES")!)
            .Split(Path.PathSeparator)
            .Where(path => path.StartsWith(runtime, StringComparison.Ordinal));
        string[] dependencies =
        [
            typeof(Tomlyn.TomlSerializer).Assembly.Location,
            typeof(System.IO.Hashing.XxHash3).Assembly.Location,
        ];
        CSharpCompilation compilation = CSharpCompilation.Create(
            "Acacia.Engine",
            trees.Append(implicitUsings),
            framework.Concat(dependencies).Distinct().Select(path => MetadataReference.CreateFromFile(path)),
            new CSharpCompilationOptions(
                OutputKind.DynamicallyLinkedLibrary,
                allowUnsafe: true,
                nullableContextOptions: NullableContextOptions.Enable
            )
        );
        List<ISourceGenerator> generators = [.. SdkGenerators.Value];
        if (compilation.GetTypeByMetadataName("Acacia.Engine.AcaciaScript") is not null)
        {
            string assembly = typeof(Acacia.SourceGenerator.BehaviourRegistrationGenerator).Assembly.Location;
            generators.AddRange(ReadGenerators(assembly));
        }
        GeneratorDriver driver = CSharpGeneratorDriver.Create(generators, parseOptions: parse);
        driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation generated,
            out ImmutableArray<Diagnostic> diagnostics
        );
        return ((CSharpCompilation)generated, diagnostics);
    }

    private static ISourceGenerator[] LoadSdkGenerators()
    {
        string root = AppContext.BaseDirectory;
        string directory = Path.Combine(root, "contract-analyzers");
        foreach (string dependency in Directory.GetFiles(directory, "*.dll"))
            Loader.AddDependencyLocation(dependency);
        return File.ReadAllLines(Path.Combine(root, "contract-analyzers.txt"))
            .Where(line => !string.IsNullOrWhiteSpace(line))
            .Distinct()
            .SelectMany(name => ReadGenerators(Path.Combine(directory, name)))
            .ToArray();
    }

    private static ImmutableArray<ISourceGenerator> ReadGenerators(string path)
    {
        AnalyzerFileReference reference = new(path, Loader);
        reference.AnalyzerLoadFailed += (_, error) =>
            throw new InvalidOperationException(
                $"Cannot load compiler generator {path}: {error.Message}",
                error.Exception
            );
        return reference.GetGenerators(LanguageNames.CSharp);
    }

    private sealed class AnalyzerLoader : IAnalyzerAssemblyLoader
    {
        private readonly Dictionary<string, string> _dependencies = new(StringComparer.OrdinalIgnoreCase);

        public AnalyzerLoader() =>
            AssemblyLoadContext.Default.Resolving += (_, name) =>
                name.Name is { } simple && _dependencies.TryGetValue(simple, out string? path)
                    ? AssemblyLoadContext.Default.LoadFromAssemblyPath(path)
                    : null;

        public void AddDependencyLocation(string fullPath) =>
            _dependencies[Path.GetFileNameWithoutExtension(fullPath)] = fullPath;

        public Assembly LoadFromPath(string fullPath) => AssemblyLoadContext.Default.LoadFromAssemblyPath(fullPath);
    }
}
