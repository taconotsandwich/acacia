using System.Collections.Immutable;
using System.Runtime.Loader;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    private const string FixedStepAsset = """
type = "acacia.input.inputactionmap"

[maps.Gameplay.actions.Throttle]
type = "Axis"

[maps.Gameplay.actions.Jump]
type = "Button"

[maps.Gameplay.actions.Move]
type = "Vector2"

[maps.Gameplay.actions.Fixed]
type = "Button"
""";

    [Fact]
    public void FixedStepFrameHoldsTheTickThenEveryActionByName()
    {
        Compilation output = RunInputActionsGenerator(
            "Demo",
            """
using System.Numerics;
using Acacia.Engine;
using Acacia.Engine.Input;
using Demo;
internal static class Consumer
{
    internal static void Subscribe(PlayerControls controls, PlayerControls.GameplayFrameHandler handler)
    {
        controls.Gameplay.FixedStep += handler;
        controls.Gameplay.FixedStep -= handler;
    }

    internal static PlayerControls.GameplayFrame Frame() =>
        new(7u, default, new InputButtonState(true, 1, false), new Vector2(1f, 0f), 0.5f);
}
""",
            out ImmutableArray<Diagnostic> diagnostics,
            new InMemoryAdditionalText("/project/Assets/Input/PlayerControls.acaciadata", FixedStepAsset)
        );

        Assert.DoesNotContain(diagnostics, d => d.Id == "ACACIA801");
        INamedTypeSymbol frame = Assert.IsAssignableFrom<INamedTypeSymbol>(
            output.GetTypeByMetadataName("Demo.PlayerControls+GameplayFrame")
        );
        Assert.Equal(TypeKind.Struct, frame.TypeKind);
        Assert.True(frame.IsReadOnly);
        Assert.True(frame.IsUnmanagedType);
        Assert.Contains(frame.GetAttributes(), a => a.AttributeClass?.Name == "StructLayoutAttribute");
        IMethodSymbol constructor = Assert.Single(frame.InstanceConstructors, c => c.Parameters.Length > 0);
        Assert.Equal(
            new[] { "tick uint", "fixed InputButtonState", "jump InputButtonState", "move Vector2", "throttle float" },
            constructor.Parameters.Select(p =>
                $"{p.Name} {p.Type.Name switch { "UInt32" => "uint", "Single" => "float", var name => name }}"
            )
        );
        Assert.Equal(
            new[] { "Tick", "Fixed", "Jump", "Move", "Throttle" },
            frame.GetMembers().OfType<IPropertySymbol>().Select(p => p.Name)
        );

        INamedTypeSymbol handler = Assert.IsAssignableFrom<INamedTypeSymbol>(
            output.GetTypeByMetadataName("Demo.PlayerControls+GameplayFrameHandler")
        );
        IParameterSymbol frameParameter = Assert.Single(handler.DelegateInvokeMethod!.Parameters);
        Assert.Equal(RefKind.In, frameParameter.RefKind);
        Assert.True(SymbolEqualityComparer.Default.Equals(frame, frameParameter.Type));

        INamedTypeSymbol actions = Assert.IsAssignableFrom<INamedTypeSymbol>(
            output.GetTypeByMetadataName("Demo.PlayerControls+GameplayActions")
        );
        IEventSymbol fixedStep = Assert.Single(actions.GetMembers("FixedStep").OfType<IEventSymbol>());
        Assert.True(SymbolEqualityComparer.Default.Equals(handler, fixedStep.Type));
        Assert.Equal(Accessibility.Public, fixedStep.DeclaredAccessibility);
    }

    [Fact]
    public void InputOnlyEngineCanCompileAndUseFixedStepFrames()
    {
        var cancellationToken = TestContext.Current.CancellationToken;
        string enginePath = Path.Combine(AppContext.BaseDirectory, "Fixtures", "InputOnly", "Acacia.Engine.dll");
        CSharpCompilation compilation = CSharpCompilation.Create(
            "InputOnlyFrameConsumer",
            [
                CSharpSyntaxTree.ParseText(
                    """
                    using Acacia.Engine;
                    using Acacia.Engine.Input;
                    using Demo;

                    public static class Consumer
                    {
                        public static bool ReadFrame()
                        {
                            var frame = new PlayerControls.GameplayFrame(
                                7u, default, new InputButtonState(true, 1, false),
                                System.Numerics.Vector2.UnitX, 0.5f);
                            return frame.Tick == 7u && frame.Jump.IsPressed && frame.Throttle == 0.5f;
                        }

                        public static void Subscribe(
                            PlayerControls controls, PlayerControls.GameplayFrameHandler handler) =>
                            controls.Gameplay.FixedStep += handler;
                    }
                    """,
                    cancellationToken: cancellationToken
                ),
            ],
            TrustedPlatformReferences.Framework.Append(MetadataReference.CreateFromFile(enginePath)),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );
        Assert.NotNull(compilation.GetTypeByMetadataName("Acacia.Engine.Input.InputUser"));
        Assert.Null(compilation.GetTypeByMetadataName("Acacia.Engine.CompilerServices.PostcardWriter"));
        Assert.Null(compilation.GetTypeByMetadataName("Acacia.Engine.CompilerServices.PostcardReader"));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            [new InputActionsGenerator().AsSourceGenerator(), new NetworkingGenerator().AsSourceGenerator()],
            additionalTexts:
            [
                new InMemoryAdditionalText("/project/Assets/Input/PlayerControls.acaciadata", FixedStepAsset),
                new InMemoryAdditionalText("/engine/input/Keyboard.acaciadata", DiagnosticKeyboardLayout),
            ],
            optionsProvider: new TestAnalyzerConfigOptionsProvider(
                new Dictionary<string, string> { ["build_property.RootNamespace"] = "Demo" }
            )
        );
        driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation output,
            out var diagnostics,
            cancellationToken
        );
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        INamedTypeSymbol frame = Assert.IsAssignableFrom<INamedTypeSymbol>(
            output.GetTypeByMetadataName("Demo.PlayerControls+GameplayFrame")
        );
        Assert.Empty(frame.GetMembers("WriteRpc"));
        Assert.Empty(frame.GetMembers("ReadRpc"));

        var load = new AssemblyLoadContext(nameof(InputOnlyEngineCanCompileAndUseFixedStepFrames), isCollectible: true);
        try
        {
            load.LoadFromAssemblyPath(enginePath);
            using var image = new MemoryStream(EmitImage(output));
            var assembly = load.LoadFromStream(image);
            var result = assembly.GetType("Consumer", throwOnError: true)!.GetMethod("ReadFrame")!.Invoke(null, null);
            Assert.True(Assert.IsType<bool>(result));
        }
        finally
        {
            load.Unload();
        }
    }

    [Fact]
    public void DescriptorsWithoutPackageReferencesReportTheirRequiredPackages()
    {
        var cancellationToken = TestContext.Current.CancellationToken;
        CSharpCompilation compilation = CSharpCompilation.Create(
            "MissingPackageConsumer",
            references: TrustedPlatformReferences.Framework,
            options: new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            [
                new InputActionsGenerator().AsSourceGenerator(),
                new MaterialBindingsGenerator().AsSourceGenerator(),
                new MorphBindingsGenerator().AsSourceGenerator(),
            ],
            additionalTexts:
            [
                new InMemoryAdditionalText("/project/PlayerControls.acaciadata", GameplayJumpAsset),
                new InMemoryAdditionalText("/project/settings/project/input.acaciadata", "[input.schemes.Keyboard]"),
                new InMemoryAdditionalText(
                    "/project/Surface.acaciadata",
                    "type = \"acacia.material.materialshader\"\nmanaged_type = \"Game.Surface\""
                ),
                new InMemoryAdditionalText(
                    "/project/Face.acaciadata",
                    "type = \"acacia.animation3d.morphbinding\"\nclass_name = \"Face\""
                ),
            ]
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation output,
            out var diagnostics,
            cancellationToken
        );

        Assert.Empty(driver.GetRunResult().GeneratedTrees);
        Assert.DoesNotContain(output.GetDiagnostics(cancellationToken), d => d.Severity == DiagnosticSeverity.Error);
        Assert.Collection(
            diagnostics.OrderBy(d => d.Id).ThenBy(d => d.GetMessage(), StringComparer.Ordinal),
            d => Assert.Contains("acacia-rendering3d", d.GetMessage()),
            d =>
            {
                Assert.Contains("acacia-animation3d", d.GetMessage());
                Assert.Contains("acacia-rendering3d", d.GetMessage());
            },
            d => Assert.Contains("acacia-input", d.GetMessage()),
            d => Assert.Contains("acacia-input", d.GetMessage())
        );
    }

    [Theory]
    [InlineData("Look", "PassThrough", "untyped value 'PassThrough'")]
    [InlineData("Tick", "Button", "generated FixedStep member")]
    [InlineData("FixedStep", "Button", "generated FixedStep member")]
    [InlineData("GameplayFrame", "Button", "generated FixedStep member")]
    [InlineData("WriteRpc", "Button", "generated FixedStep member")]
    [InlineData("ReadRpc", "Button", "generated FixedStep member")]
    [InlineData("tick", "Button", "constructor parameter 'tick'")]
    [InlineData("jump", "Button", "constructor parameter 'jump'")]
    public void MapThatCannotFormAFrameHasNoFixedStepEventAndSaysWhy(string action, string type, string reason)
    {
        string asset =
            GameplayJumpAsset
            + $"""

[maps.Gameplay.actions.{action}]
type = "{type}"

[maps.Menu.actions.Confirm]
type = "Button"
""";

        Compilation output = RunInputActionsGenerator(
            "Demo",
            "internal static class Consumer { }",
            out ImmutableArray<Diagnostic> diagnostics,
            new InMemoryAdditionalText("/project/Assets/Input/PlayerControls.acaciadata", asset)
        );

        INamedTypeSymbol actions = Assert.IsAssignableFrom<INamedTypeSymbol>(
            output.GetTypeByMetadataName("Demo.PlayerControls+GameplayActions")
        );
        Assert.Empty(actions.GetMembers("FixedStep").OfType<IEventSymbol>());
        Assert.Null(output.GetTypeByMetadataName("Demo.PlayerControls+GameplayFrameHandler"));
        Assert.NotNull(output.GetTypeByMetadataName("Demo.PlayerControls+MenuFrame"));

        Diagnostic diagnostic = Assert.Single(diagnostics, d => d.Id == "ACACIA801");
        Assert.Equal(DiagnosticSeverity.Info, diagnostic.Severity);
        string message = diagnostic.GetMessage();
        Assert.Contains("'Gameplay'", message);
        Assert.Contains($"'{action}'", message);
        Assert.Contains(reason, message);
    }
}
