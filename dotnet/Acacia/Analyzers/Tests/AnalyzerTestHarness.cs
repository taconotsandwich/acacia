using System.Collections.Immutable;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.Diagnostics;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.Analyzers.Tests;

internal static class AnalyzerTestHarness
{
    public static MetadataReference CreateCompilationReference(
        string assemblyName,
        IEnumerable<(string Path, string Source)> files
    )
    {
        var parseOptions = CSharpParseOptions.Default.WithLanguageVersion(LanguageVersion.Preview);
        SyntaxTree[] trees = files.Select(f => CSharpSyntaxTree.ParseText(f.Source, parseOptions, f.Path)).ToArray();
        CSharpCompilation compilation = CSharpCompilation.Create(
            assemblyName,
            trees,
            BaseReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );
        return compilation.ToMetadataReference();
    }

    public static async Task<ImmutableArray<Diagnostic>> RunAsync(
        DiagnosticAnalyzer analyzer,
        IEnumerable<(string Path, string Source)> files,
        string assemblyName = "Acacia.Engine",
        string? rustPublicApiTsv = null,
        IReadOnlyDictionary<string, string>? globalOptions = null,
        IEnumerable<MetadataReference>? extraReferences = null,
        IEnumerable<string>? preprocessorSymbols = null
    )
    {
        var parseOptions = CSharpParseOptions.Default.WithLanguageVersion(LanguageVersion.Preview);
        if (preprocessorSymbols != null)
        {
            parseOptions = parseOptions.WithPreprocessorSymbols(preprocessorSymbols);
        }

        SyntaxTree[] trees = files.Select(f => CSharpSyntaxTree.ParseText(f.Source, parseOptions, f.Path)).ToArray();

        List<MetadataReference> refs = BaseReferences();
        if (extraReferences != null)
        {
            refs.AddRange(extraReferences);
        }

        var specificOptions = analyzer.SupportedDiagnostics.ToDictionary(
            d => d.Id,
            d => d.DefaultSeverity == DiagnosticSeverity.Error ? ReportDiagnostic.Error : ReportDiagnostic.Warn
        );

        var compilationOptions = new CSharpCompilationOptions(
            OutputKind.DynamicallyLinkedLibrary
        ).WithSpecificDiagnosticOptions(specificOptions);

        CSharpCompilation compilation = CSharpCompilation.Create(assemblyName, trees, refs, compilationOptions);

        var additionalFiles = ImmutableArray<AdditionalText>.Empty;
        if (rustPublicApiTsv != null)
        {
            additionalFiles = ImmutableArray.Create<AdditionalText>(
                new InMemoryAdditionalText("/repo/.config/rust-public-api.tsv", rustPublicApiTsv)
            );
        }

        var options =
            globalOptions != null
                ? new AnalyzerOptions(additionalFiles, new InMemoryConfigOptionsProvider(globalOptions))
                : new AnalyzerOptions(additionalFiles);
        CompilationWithAnalyzers withAnalyzers = compilation.WithAnalyzers(ImmutableArray.Create(analyzer), options);

        return await withAnalyzers.GetAnalyzerDiagnosticsAsync().ConfigureAwait(false);
    }

    private static List<MetadataReference> BaseReferences()
    {
        var refs = new List<MetadataReference>
        {
            MetadataReference.CreateFromFile(typeof(object).Assembly.Location),
            MetadataReference.CreateFromFile(typeof(Enumerable).Assembly.Location),
            MetadataReference.CreateFromFile(
                typeof(System.Runtime.AssemblyTargetedPatchBandAttribute).Assembly.Location
            ),
        };
        string runtimeDir = Path.GetDirectoryName(typeof(object).Assembly.Location)!;
        string systemRuntime = Path.Combine(runtimeDir, "System.Runtime.dll");
        if (File.Exists(systemRuntime))
        {
            refs.Add(MetadataReference.CreateFromFile(systemRuntime));
        }

        string systemCollections = Path.Combine(runtimeDir, "System.Collections.dll");
        if (File.Exists(systemCollections))
        {
            refs.Add(MetadataReference.CreateFromFile(systemCollections));
        }

        return refs;
    }

    private sealed class InMemoryAdditionalText : AdditionalText
    {
        private readonly SourceText text;

        public InMemoryAdditionalText(string path, string content)
        {
            Path = path;
            text = SourceText.From(content, Encoding.UTF8);
        }

        public override string Path { get; }

        public override SourceText GetText(CancellationToken cancellationToken = default) => text;
    }

    private sealed class InMemoryConfigOptionsProvider : AnalyzerConfigOptionsProvider
    {
        private readonly InMemoryConfigOptions globalOptions;

        public InMemoryConfigOptionsProvider(IReadOnlyDictionary<string, string> values)
        {
            globalOptions = new InMemoryConfigOptions(values);
        }

        public override AnalyzerConfigOptions GlobalOptions => globalOptions;

        public override AnalyzerConfigOptions GetOptions(SyntaxTree tree) => InMemoryConfigOptions.Empty;

        public override AnalyzerConfigOptions GetOptions(AdditionalText textFile) => InMemoryConfigOptions.Empty;
    }

    private sealed class InMemoryConfigOptions : AnalyzerConfigOptions
    {
        public static readonly InMemoryConfigOptions Empty = new InMemoryConfigOptions(
            new Dictionary<string, string>()
        );

        private readonly IReadOnlyDictionary<string, string> values;

        public InMemoryConfigOptions(IReadOnlyDictionary<string, string> values)
        {
            this.values = values;
        }

        public override bool TryGetValue(string key, out string value) => values.TryGetValue(key, out value!);
    }
}
