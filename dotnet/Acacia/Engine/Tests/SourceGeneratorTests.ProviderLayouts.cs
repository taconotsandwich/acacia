using System.Runtime.Loader;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Input;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    private const string ProviderLayout = """
type = "acacia.input.inputdevicelayout"
name = "SpecialPad"
extends = "Gamepad"
controls = [{ name = "Paddle", value = "button", usages = ["Launch"] }]
""";

    [Fact]
    public void ProviderLayoutGeneratesControlStatics()
    {
        var output = GenerateProviderLayoutAssembly(out _);
        var controls = Assert.IsAssignableFrom<INamedTypeSymbol>(
            output.GetTypeByMetadataName("Demo.SpecialPadControls")
        );
        Assert.Equal(
            "Acacia.Engine.Input.InputControlPath",
            Assert.Single(controls.GetMembers("Paddle").OfType<IPropertySymbol>()).Type.ToDisplayString()
        );
        Assert.Equal(
            "Acacia.Engine.Input.InputDeviceLayout",
            Assert.Single(controls.GetMembers("Layout").OfType<IPropertySymbol>()).Type.ToDisplayString()
        );
        Assert.Null(output.GetTypeByMetadataName("Demo.GamepadControls"));
        Assert.Null(output.GetTypeByMetadataName("Demo.ForeignControls"));
        Assert.DoesNotContain(output.GetDiagnostics(TestContext.Current.CancellationToken), diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error
        );
    }

    [Fact]
    public void GeneratedStaticEqualsTheParsedPath()
    {
        var output = GenerateProviderLayoutAssembly(out _);
        using var image = new MemoryStream();
        var emitted = output.Emit(image, cancellationToken: TestContext.Current.CancellationToken);
        Assert.True(emitted.Success, string.Join("\n", emitted.Diagnostics));
        image.Position = 0;
        var load = new AssemblyLoadContext("ProviderLayouts", isCollectible: true);
        try
        {
            var assembly = load.LoadFromStream(image);
            var facade = Assert.Single(assembly.GetTypes(), type => type.Name == "AcaciaGeneratedModule");
            var controls = assembly.GetType("Demo.SpecialPadControls")!;
            for (int generation = 0; generation < 2; generation++)
            {
                using var world = NativeInputWorld.Install();
                if (generation != 0)
                    _ = InputControlPath.Of(Key.Space);
                facade.GetMethod("RegisterInputLayouts")!.Invoke(null, null);
                typeof(InputProviderRegistration).GetMethod("ApplyLayouts")!.Invoke(null, null);
                facade.GetMethod("RegisterInputLayouts")!.Invoke(null, null);
                InputProviderRegistration.ApplyLayouts();
                InputProviderRegistration.Register(() =>
                    new LayoutTestProvider((InputDeviceLayout)controls.GetProperty("Layout")!.GetValue(null)!)
                );
                InputProviderRuntime.BeginGeneration();
                ScriptBridge.InvokeInputProviders();
                world.PollProviders();
                Assert.True(InputControlPath.TryParse("SpecialPad/Paddle", out var parsed));
                Assert.Equal(parsed, (InputControlPath)controls.GetProperty("Paddle")!.GetValue(null)!);
                Assert.Equal(
                    InputControlPath.Of(GamepadButton.South),
                    (InputControlPath)controls.GetProperty("South")!.GetValue(null)!
                );
                Assert.Equal("SpecialPad", ((InputDeviceLayout)controls.GetProperty("Layout")!.GetValue(null)!).Name);
                Assert.True(Assert.Single(Input.Input.Devices).IsConnected);
                InputSession.End();
            }
        }
        finally
        {
            InputSession.End();
            load.Unload();
        }
    }

    [Fact]
    public void ProviderLayoutsResolveAcrossRegistrationOrderAndRejectConflictsAtomically()
    {
        using var world = NativeInputWorld.Install();
        InputProviderRegistration.AddLayout(
            """{"name":"ChildPad","extends":"ParentPad","controls":[{"name":"Paddle","value":"button"}]}"""u8
        );
        InputProviderRegistration.AddLayout("""{"name":"ParentPad","extends":"Gamepad","controls":[]}"""u8);
        InputProviderRegistration.ApplyLayouts();
        Assert.True(InputProviderRegistration.Layout("ChildPad"u8).Is(InputLayouts.Gamepad));
        InputProviderRegistration.AddLayout("""{"name":"ShouldNotLoad","controls":[]}"""u8);
        InputProviderRegistration.AddLayout("""{"name":"ParentPad","controls":[]}"""u8);
        Assert.Throws<InvalidOperationException>(InputProviderRegistration.ApplyLayouts);
        Assert.False(InputProviderRegistration.Layout("ShouldNotLoad"u8).IsValid);
        Assert.True(InputProviderRegistration.Layout("ChildPad"u8).Is(InputLayouts.Gamepad));
    }

    [Theory]
    [InlineData("type='acacia.input.inputdevicelayout'\nname='Pad'\nextends='Missing'", "Missing")]
    [InlineData("type='acacia.input.inputdevicelayout'\nname='Pad'\nextends='Pad'", "cycle")]
    [InlineData(
        "type='acacia.input.inputdevicelayout'\nname='Pad'\ncontrols=[{name='Paddle',value='unknown'}]",
        "unknown"
    )]
    [InlineData(
        "type='acacia.input.inputdevicelayout'\nname='Pad'\ncontrols=[{name='Paddle',value='button',usage=['Launch']}]",
        "usage"
    )]
    public void ProviderLayoutErrorsAreBuildDiagnostics(string layout, string detail)
    {
        var compilation = CSharpCompilation.Create(
            "InvalidLayout",
            references: PlatformReferences(),
            options: new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() },
            additionalTexts: new[] { new InMemoryAdditionalText("/provider/layouts/Pad.acaciadata", layout) },
            optionsProvider: new TestAnalyzerConfigOptionsProvider(
                new Dictionary<string, string>
                {
                    ["build_property.AcaciaGameAssembly"] = "true",
                    ["build_property.MSBuildProjectDirectory"] = "/provider",
                }
            )
        );
        driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out _,
            out var diagnostics,
            TestContext.Current.CancellationToken
        );
        var error = Assert.Single(diagnostics, diagnostic => diagnostic.Id == "ACACIA802");
        Assert.Contains(detail, error.GetMessage());
        Assert.Equal("/provider/layouts/Pad.acaciadata", error.Location.GetLineSpan().Path);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void ProviderLayoutsWaitForThePlayWorldWhenAnEntryAssemblyLoads(bool alreadyPlaying)
    {
        InputSession.End();
        ScriptSerializer.ClearGeneratedBindings();
        var output = GenerateProviderLayoutAssembly(out _, entry: true);
        using var image = new MemoryStream();
        var emitted = output.Emit(image, cancellationToken: TestContext.Current.CancellationToken);
        Assert.True(emitted.Success, string.Join("\n", emitted.Diagnostics));
        image.Position = 0;
        var load = new AssemblyLoadContext("EarlyProviderLayout", isCollectible: true);
        NativeInputWorld? world = null;
        try
        {
            if (alreadyPlaying)
            {
                world = NativeInputWorld.Install();
                InputProviderRuntime.BeginGeneration();
            }
            var assembly = load.LoadFromStream(image);
            var controls = assembly.GetType("Demo.SpecialPadControls")!;
            var bootstrap = assembly.GetType("Acacia.Engine.GeneratedRuntimeBootstrap")!;
            bootstrap.GetMethod("Initialize")!.Invoke(null, null);
            world ??= NativeInputWorld.Install();
            try
            {
                InputProviderRegistration.Register(() =>
                    new LayoutTestProvider((InputDeviceLayout)controls.GetProperty("Layout")!.GetValue(null)!)
                );
                InputProviderRuntime.BeginGeneration();
                ScriptBridge.InvokeInputProviders();
                world.PollProviders();
                Assert.Equal("SpecialPad", Assert.Single(Input.Input.Devices).Layout.Name);
            }
            finally
            {
                InputSession.End();
            }
        }
        finally
        {
            InputSession.End();
            world?.Dispose();
            ScriptSerializer.ClearGeneratedBindings();
            load.Unload();
        }
    }

    private static Compilation GenerateProviderLayoutAssembly(out GeneratorDriver driver, bool entry = false)
    {
        const string code = """
namespace Demo;
public sealed class LayoutConsumer { }
""";
        var compilation = CSharpCompilation.Create(
            "ProviderLayoutAssembly",
            new[] { CSharpSyntaxTree.ParseText(code) },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true)
        );
        var options = new Dictionary<string, string>
        {
            ["build_property.AcaciaGameAssembly"] = "true",
            ["build_property.MSBuildProjectDirectory"] = "/provider",
            ["build_property.RootNamespace"] = "Demo",
            ["build_property.AcaciaEntryAssembly"] = entry ? "true" : "false",
        };
        var files = new AdditionalText[]
        {
            new InMemoryAdditionalText("/provider/layouts/SpecialPad.acaciadata", ProviderLayout),
            new InMemoryAdditionalText(
                "/engine/layouts/Gamepad.acaciadata",
                "type = 'acacia.input.inputdevicelayout'\nname = 'Gamepad'\ncontrols = [{name='South',value='button'}]"
            ),
            new InMemoryAdditionalText(
                "/other/layouts/Foreign.acaciadata",
                "type = 'acacia.input.inputdevicelayout'\nname = 'Foreign'\ncontrols = [{name='Extra',value='axis'}]"
            ),
        };
        driver = CSharpGeneratorDriver.Create(
            new[]
            {
                new BehaviourRegistrationGenerator().AsSourceGenerator(),
                new DataAssetGenerator().AsSourceGenerator(),
                new InputActionsGenerator().AsSourceGenerator(),
            },
            additionalTexts: files,
            optionsProvider: new TestAnalyzerConfigOptionsProvider(options)
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out var output, out var diagnostics);
        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        return output;
    }

    private sealed class LayoutTestProvider(InputDeviceLayout layout) : InputDeviceProvider
    {
        protected internal override void Start(InputProviderContext context) =>
            context.AddDevice(new(layout, "Layout provider"));
    }
}
