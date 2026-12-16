using System.Reflection;
using Acacia.Engine.CompilerServices;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void GameAssemblyProviderShapedClassGetsNoProviderRegistration()
    {
        const string code = """
namespace Demo;
public class CustomPadProvider
{
    public void Start(object context) { }
    public void Poll() { }
    public void Stop() { }
}
""";
        var compilation = CSharpCompilation.Create(
            "ProviderShapedGameAssembly",
            new[] { CSharpSyntaxTree.ParseText(code, cancellationToken: TestContext.Current.CancellationToken) },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true)
        );
        var options = new Dictionary<string, string>
        {
            ["build_property.AcaciaGameAssembly"] = "true",
            ["build_property.AcaciaEntryAssembly"] = "true",
        };
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[]
            {
                new BehaviourRegistrationGenerator().AsSourceGenerator(),
                new DataAssetGenerator().AsSourceGenerator(),
            },
            optionsProvider: new TestAnalyzerConfigOptionsProvider(options)
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out var output,
            out var diagnostics,
            TestContext.Current.CancellationToken
        );
        Assert.DoesNotContain(diagnostics, item => item.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(output.GetDiagnostics(TestContext.Current.CancellationToken), item =>
            item.Severity == DiagnosticSeverity.Error
        );
        var generated = driver.GetRunResult().Results.SelectMany(result => result.GeneratedSources).ToList();
        var registration = Assert
            .Single(generated, source => source.HintName == "InputProviderRegistration.g.cs")
            .SourceText.ToString();
        Assert.DoesNotContain("InputProviderRegistration.Register", registration);
        Assert.DoesNotContain("CustomPadProvider", registration);
        var facade = Assert
            .Single(generated, source => source.HintName == "AcaciaGeneratedModule.g.cs")
            .SourceText.ToString();
        Assert.DoesNotContain("RegisterInputProviders", facade);
        var bootstrap = Assert
            .Single(generated, source => source.HintName == "GeneratedRuntimeBootstrap.g.cs")
            .SourceText.ToString();
        Assert.DoesNotContain("RegisterInputProviders", bootstrap);
        Assert.DoesNotContain("GeneratedInputProviderRegistration.RegisterAll", bootstrap);
    }

    [Fact]
    public void InputDeviceProviderTypesAreInternal()
    {
        Assert.False(typeof(InputDeviceProvider).IsPublic);
        Assert.False(typeof(InputProviderContext).IsPublic);
        Assert.Null(typeof(InputProviderRegistration).GetMethod("Register", BindingFlags.Public | BindingFlags.Static));
    }
}
