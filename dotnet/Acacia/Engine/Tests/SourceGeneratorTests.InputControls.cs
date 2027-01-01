using System.Collections.Immutable;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    private const string GameplayJumpAsset = """
type = "acacia.input.inputactionmap"

[maps.Gameplay.actions.Jump]
type = "Button"
""";

    [Fact]
    public void TwoAssetsWithTheSameMapNameGenerateTwoTypes()
    {
        Compilation output = RunInputActionsGenerator(
            "Demo",
            """
using Acacia.Engine;
using Acacia.Engine.Input;
using Demo;
internal static class Consumer
{
    internal static InputAction<bool> Jump(PlayerControls controls) => controls.Gameplay.Jump;
    internal static InputAction<bool> Accelerate(VehicleControls controls) => controls.Gameplay.Accelerate;
    internal static InputActionMap Map => PlayerControls.Maps.Gameplay;
}
""",
            new InMemoryAdditionalText("/project/Assets/Input/PlayerControls.acaciadata", GameplayJumpAsset),
            new InMemoryAdditionalText(
                "/project/Assets/Input/VehicleControls.acaciadata",
                GameplayJumpAsset.Replace("Jump", "Accelerate")
            )
        );

        INamedTypeSymbol controls = Assert.IsAssignableFrom<INamedTypeSymbol>(
            output.GetTypeByMetadataName("Demo.PlayerControls")
        );
        Assert.Equal(TypeKind.Struct, controls.TypeKind);
        Assert.True(controls.IsReadOnly);
        Assert.NotNull(output.GetTypeByMetadataName("Demo.PlayerControls+GameplayActions"));
        Assert.NotNull(output.GetTypeByMetadataName("Demo.VehicleControls+GameplayActions"));
        Assert.NotNull(output.GetTypeByMetadataName("Demo.PlayerControls+Maps"));
        Assert.Null(output.GetTypeByMetadataName("Acacia.Engine.Actions"));
    }

    [Fact]
    public void NamespaceKeyChoosesTheNamespace()
    {
        Compilation output = RunInputActionsGenerator(
            "Demo",
            """
using Acacia.Engine;
using Acacia.Engine.Input;
internal static class Consumer
{
    internal static InputAction<bool> Jump(Demo.Input.PlayerControls controls) => controls.Gameplay.Jump;
    internal static InputAction<bool> Back(Demo.MenuControls controls) => controls.Gameplay.Back;
    internal static InputActionMap Map => Demo.Input.PlayerControls.Maps.Gameplay;
}
""",
            new InMemoryAdditionalText(
                "/project/Assets/Input/PlayerControls.acaciadata",
                "namespace = \"Demo.Input\"\n" + GameplayJumpAsset
            ),
            new InMemoryAdditionalText(
                "/project/Assets/Input/MenuControls.acaciadata",
                GameplayJumpAsset.Replace("Jump", "Back")
            )
        );

        Assert.NotNull(output.GetTypeByMetadataName("Demo.Input.PlayerControls"));
        Assert.Null(output.GetTypeByMetadataName("Demo.PlayerControls"));
        Assert.NotNull(output.GetTypeByMetadataName("Demo.MenuControls"));
    }

    private static Compilation RunInputActionsGenerator(
        string rootNamespace,
        string consumerSource,
        params InMemoryAdditionalText[] assets
    ) => RunInputActionsGenerator(rootNamespace, consumerSource, out _, assets);

    /// Runs the input generator over <paramref name="assets"/>; <paramref name="generatorDiagnostics"/> holds what it
    /// reported.
    private static Compilation RunInputActionsGenerator(
        string rootNamespace,
        string consumerSource,
        out ImmutableArray<Diagnostic> generatorDiagnostics,
        params InMemoryAdditionalText[] assets
    )
    {
        CSharpCompilation compilation = CSharpCompilation.Create(
            "InputControlsGeneratorTest",
            new[] { CSharpSyntaxTree.ParseText(consumerSource) },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );
        var options = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
        {
            ["build_property.RootNamespace"] = rootNamespace,
        };
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new InputActionsGenerator().AsSourceGenerator() },
            additionalTexts: ImmutableArray<AdditionalText>.CastUp(
                assets
                    .Append(new InMemoryAdditionalText("/engine/input/Keyboard.acaciadata", DiagnosticKeyboardLayout))
                    .ToImmutableArray()
            ),
            optionsProvider: new TestAnalyzerConfigOptionsProvider(options)
        );
        driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation output, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(output.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);
        generatorDiagnostics = diagnostics;
        return output;
    }

    private const string DiagnosticKeyboardLayout = """
type = "acacia.input.inputdevicelayout"
name = "Keyboard"
controls = [
    { name = "Space", value = "button", usages = ["Submit"] },
    { name = "KeyW", value = "button" },
    { name = "KeyS", value = "button" },
    { name = "KeyA", value = "button" },
    { name = "KeyD", value = "button" },
]
""";
}
