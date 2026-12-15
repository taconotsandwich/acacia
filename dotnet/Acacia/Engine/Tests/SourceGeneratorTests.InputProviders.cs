using System.Runtime.Loader;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void InputProvidersAreRegisteredOnceAcrossPartialAndAbstractBases()
    {
        const string code = """
using Acacia.Engine;
namespace Demo;
public abstract class ProviderBase : InputDeviceProvider { }
public partial class Pad : ProviderBase
{
    public static int Starts, Stops;
    protected override void Start(InputProviderContext context)
    {
        Starts++;
        context.AddDevice(new(InputLayouts.Gamepad, "Generated provider"));
    }
    protected override void Stop() => Stops++;
}
public partial class Pad { }
""";
        var compilation = CSharpCompilation.Create(
            "ProviderAssembly",
            new[] { CSharpSyntaxTree.ParseText(code, cancellationToken: TestContext.Current.CancellationToken) },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true)
        );
        var options = new Dictionary<string, string> { ["build_property.AcaciaGameAssembly"] = "true" };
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
        var registration = Assert
            .Single(driver.GetRunResult().Results.SelectMany(result => result.GeneratedSources), source =>
                source.HintName == "InputProviderRegistration.g.cs"
            )
            .SourceText.ToString();
        Assert.Equal(1, registration.Split("new global::Demo.Pad()", StringSplitOptions.None).Length - 1);
        Assert.DoesNotContain("new global::Demo.ProviderBase", registration);
        Assert.Contains(
            "RegisterInputProviders",
            Assert
                .Single(driver.GetRunResult().Results.SelectMany(result => result.GeneratedSources), source =>
                    source.HintName == "AcaciaGeneratedModule.g.cs"
                )
                .SourceText.ToString()
        );
        using var image = new MemoryStream();
        var emitted = output.Emit(image, cancellationToken: TestContext.Current.CancellationToken);
        Assert.True(emitted.Success, string.Join("\n", emitted.Diagnostics));
        image.Position = 0;
        var load = new AssemblyLoadContext("GeneratedProvider", isCollectible: true);
        using var world = NativeInputWorld.Install();
        try
        {
            var assembly = load.LoadFromStream(image);
            var facade = Assert.Single(assembly.GetTypes(), type => type.Name == "AcaciaGeneratedModule");
            var register = facade.GetMethod("RegisterInputProviders")!;
            var pad = assembly.GetType("Demo.Pad")!;
            for (int generation = 1; generation <= 2; generation++)
            {
                register.Invoke(null, null);
                register.Invoke(null, null);
                InputProviderRuntime.BeginGeneration();
                ScriptBridge.InvokeInputProviders();
                world.PollProviders();
                Assert.Single(Input.Devices);
                Assert.Equal(generation, pad.GetField("Starts")!.GetValue(null));
                InputSession.End();
                world.PollProviders();
                Assert.Empty(Input.Devices);
                Assert.Equal(generation, pad.GetField("Stops")!.GetValue(null));
            }
        }
        finally
        {
            InputSession.End();
            load.Unload();
        }
    }

    [Theory]
    [InlineData(
        "public class Outer { public class Pad : InputDeviceProvider { protected override void "
            + "Start(InputProviderContext c) {} } }",
        false
    )]
    [InlineData(
        "public class Pad<T> : InputDeviceProvider { protected override void Start(InputProviderContext c) {} }",
        true
    )]
    [InlineData(
        "public class Pad : InputDeviceProvider { private Pad() {} protected override void Start(InputProviderContext "
            + "c) {} }",
        true
    )]
    public void ProviderRegistrationReportsUnconstructibleTypes(string declaration, bool invalid)
    {
        var compilation = CSharpCompilation.Create(
            "ProviderConstruction",
            new[]
            {
                CSharpSyntaxTree.ParseText(
                    "using Acacia.Engine; " + declaration,
                    cancellationToken: TestContext.Current.CancellationToken
                ),
            },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() },
            optionsProvider: new TestAnalyzerConfigOptionsProvider(
                new Dictionary<string, string> { ["build_property.AcaciaGameAssembly"] = "true" }
            )
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out _,
            out var diagnostics,
            TestContext.Current.CancellationToken
        );
        Assert.Equal(invalid, diagnostics.Any(item => item.Id == "ACACIA803"));
        if (!invalid)
            Assert.Contains(
                "new global::Outer.Pad()",
                Assert
                    .Single(driver.GetRunResult().Results.SelectMany(result => result.GeneratedSources), source =>
                        source.HintName == "InputProviderRegistration.g.cs"
                    )
                    .SourceText.ToString()
            );
    }

    [Fact]
    public void ReferencedProviderAssemblyMustHaveGeneratedRegistration()
    {
        var library = CSharpCompilation.Create(
            "UnwovenProvider",
            new[]
            {
                CSharpSyntaxTree.ParseText(
                    "public class Pad : Acacia.Engine.InputDeviceProvider { protected override void Start(Acacia."
                        + "Engine.InputProviderContext c) {} }",
                    cancellationToken: TestContext.Current.CancellationToken
                ),
            },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );
        using var image = new MemoryStream();
        var emitted = library.Emit(image, cancellationToken: TestContext.Current.CancellationToken);
        Assert.True(emitted.Success, string.Join("\n", emitted.Diagnostics));
        var compilation = CSharpCompilation.Create(
            "ProviderEntry",
            references: PlatformReferences().Append(MetadataReference.CreateFromImage(image.ToArray())),
            options: new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() },
            optionsProvider: new TestAnalyzerConfigOptionsProvider(
                new Dictionary<string, string>
                {
                    ["build_property.AcaciaGameAssembly"] = "true",
                    ["build_property.AcaciaEntryAssembly"] = "true",
                }
            )
        );
        driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out _,
            out var diagnostics,
            TestContext.Current.CancellationToken
        );
        Assert.Contains("UnwovenProvider", Assert.Single(diagnostics, item => item.Id == "ACACIA006").GetMessage());
    }
}
