using Acacia.Engine.Http;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class HttpGeneratorTests
{
    [Fact]
    public void GeneratedBootstrap_IsPackageGatedAndRegistersJsonContexts()
    {
        const string userCode = """
using System.Text.Json.Serialization;

namespace Game;

internal sealed record SessionRequest(string PlayerId);

[JsonSerializable(typeof(SessionRequest))]
internal partial class GameJsonContext : JsonSerializerContext
{
}
""";

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode, cancellationToken: TestContext.Current.CancellationToken);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "HttpGeneratorTest",
            new[] { tree },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));
        GeneratorDriver driver = CSharpGeneratorDriver.Create(new HttpGenerator());
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out _,
            out var diagnostics,
            TestContext.Current.CancellationToken);

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult generated = Assert.Single(result.GeneratedSources);
        string source = generated.SourceText.ToString();

        Assert.Contains(
            "#if ACACIA_SERVER && !ACACIA_BROWSER && (!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP)",
            source);
        Assert.Contains(
            "global::Acacia.Engine.Http.ServerHttpRuntimeBootstrap.Initialize();",
            source);
        Assert.Contains(
            "global::Acacia.Engine.Http.HttpTypeRegistry.Register(global::Game.GameJsonContext.Default);",
            source);
    }

    private static MetadataReference[] PlatformReferences()
    {
        string? trustedPlatformAssemblies = (string?)AppContext.GetData("TRUSTED_PLATFORM_ASSEMBLIES");
        Assert.False(string.IsNullOrWhiteSpace(trustedPlatformAssemblies));

        List<MetadataReference> references = trustedPlatformAssemblies
            .Split(Path.PathSeparator)
            .Select(path => MetadataReference.CreateFromFile(path))
            .ToList<MetadataReference>();
        references.Add(MetadataReference.CreateFromFile(typeof(AcaciaHttp).Assembly.Location));
        return references.ToArray();
    }
}
