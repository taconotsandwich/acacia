using System.Collections.Immutable;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void UnknownControlPathIsABuildError() =>
        AssertInputAssetError(BoundJump("path = \"Keyboard/Spcae\""), "Keyboard/Spcae");

    [Fact]
    public void UnknownUsageIsABuildError() =>
        AssertInputAssetError(BoundJump("usage = \"MissingRole\""), "MissingRole");

    [Fact]
    public void UndeclaredSchemeIsABuildError() =>
        AssertInputAssetError(BoundJump("path = \"Keyboard/Space\"\nscheme = \"MissingScheme\""), "MissingScheme");

    [Fact]
    public void DuplicateBindingIdIsABuildError() =>
        AssertInputAssetError(
            BoundJump(
                """
id = "jumpKey"
path = "Keyboard/Space"
[[maps.Gameplay.actions.Jump.bindings]]
id = "jumpKey"
path = "Keyboard/KeyW"
"""
            ),
            "jumpKey"
        );

    [Theory]
    [InlineData("4key")]
    [InlineData("key@pad")]
    [InlineData("key#part")]
    [InlineData("key.part")]
    public void InvalidBindingIdIsABuildError(string id) =>
        AssertInputAssetError(BoundJump($"id = \"{id}\"\npath = \"Keyboard/Space\""), id);

    [Theory]
    [InlineData("path = \"Keyboard/Space\"\nusage = \"Submit\"")]
    [InlineData("path = \"Keyboard/Space\"\ncomposite = \"TwoKey\"")]
    public void AmbiguousBindingIsABuildError(string binding) =>
        AssertInputAssetError(BoundJump(binding), "more than one");

    [Theory]
    [InlineData("processors = [\"MissingProcessor(1)\"]", "MissingProcessor")]
    [InlineData("interaction = \"MissingInteraction(1)\"", "MissingInteraction")]
    public void UnknownBindingOperationIsABuildError(string operation, string name) =>
        AssertInputAssetError(BoundJump("path = \"Keyboard/Space\"\n" + operation), name);

    [Theory]
    [InlineData("Chorded(Gameplay/Jump)")]
    [InlineData("Combo(0.3, Gameplay/Jump, Gameplay/Jump)")]
    [InlineData("Pulse(0.1)")]
    public void ChordedComboAndPulseAreAccepted(string interaction)
    {
        var (output, diagnostics) = RunInputDiagnosticGenerator(
            new InMemoryAdditionalText(
                "/project/PlayerControls.acaciadata",
                BoundJump($"path = \"Keyboard/Space\"\ninteraction = \"{interaction}\"")
            )
        );
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.NotNull(output.GetTypeByMetadataName("Demo.PlayerControls+GameplayActions"));
    }

    [Theory]
    [InlineData("Chorded(Gameplay/Aim)", "Gameplay/Aim")]
    [InlineData("Combo(0.3, Gameplay/Jump, Gameplay/Dash)", "Gameplay/Dash")]
    public void InteractionNamingAnUndeclaredActionIsABuildError(string interaction, string named) =>
        AssertInputAssetError(BoundJump($"path = \"Keyboard/Space\"\ninteraction = \"{interaction}\""), named);

    [Fact]
    public void UnknownActionTypeIsABuildError() =>
        AssertInputAssetError(GameplayJumpAsset.Replace("\"Button\"", "\"UnknownAction\""), "UnknownAction");

    [Fact]
    public void DuplicateActionAcrossAssetsIsABuildError()
    {
        var files = new[]
        {
            new InMemoryAdditionalText("/project/PlayerControls.acaciadata", GameplayJumpAsset),
            new InMemoryAdditionalText("/project/OtherControls.acaciadata", GameplayJumpAsset),
        };
        var (_, diagnostics) = RunInputDiagnosticGenerator(files);
        Assert.Contains(diagnostics, d =>
            d.Severity == DiagnosticSeverity.Error && d.GetMessage().Contains("Gameplay/Jump", StringComparison.Ordinal)
        );
    }

    [Fact]
    public void UnknownFieldTypeIsABuildError() =>
        AssertInputAssetError(
            """
type = "acacia.input.inputactionmap"
[valueTypes.Motion]
fields = [{ name = "Amount", type = "UnknownField" }]
[maps.Gameplay.actions.Move]
type = "PassThrough"
value = "Motion"
""",
            "UnknownField"
        );

    [Fact]
    public void PathFromAProviderLayoutIsAccepted()
    {
        var (output, diagnostics) = RunInputDiagnosticGenerator(
            new InMemoryAdditionalText("/project/PlayerControls.acaciadata", BoundJump("path = \"SpecialPad/Paddle\"")),
            new InMemoryAdditionalText(
                "/provider/assets/SpecialPad.acaciadata",
                """
type = "acacia.input.inputdevicelayout"
name = "SpecialPad"
extends = "Keyboard"
controls = [{ name = "Paddle", value = "button", usages = ["Launch"] }]
"""
            )
        );
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(output.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );
        Assert.NotNull(output.GetTypeByMetadataName("Demo.PlayerControls+GameplayActions"));
    }

    [Theory]
    [InlineData("")]
    [InlineData("type = \"OtherAsset\"\n")]
    public void UntypedAndOtherAssetsCannotDeclareInputControls(string header)
    {
        var (_, diagnostics) = RunInputDiagnosticGenerator(
            new InMemoryAdditionalText("/project/PlayerControls.acaciadata", BoundJump("path = \"SpecialPad/Paddle\"")),
            new InMemoryAdditionalText(
                "/provider/layouts/SpecialPad.acaciadata",
                header
                    + """
name = "SpecialPad"
controls = [{ name = "Paddle", value = "button" }]
"""
            )
        );
        Assert.Contains(diagnostics, diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error
            && diagnostic.GetMessage().Contains("SpecialPad/Paddle", StringComparison.Ordinal)
        );
    }

    [Fact]
    public void KeywordActionNameIsEscaped()
    {
        var (output, diagnostics) = RunInputDiagnosticGenerator(
            new InMemoryAdditionalText("/project/PlayerControls.acaciadata", GameplayJumpAsset.Replace("Jump", "class"))
        );
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(output.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );
        INamedTypeSymbol actions = Assert.IsAssignableFrom<INamedTypeSymbol>(
            output.GetTypeByMetadataName("Demo.PlayerControls+GameplayActions")
        );
        Assert.Single(actions.GetMembers("class").OfType<IPropertySymbol>());
    }

    [Theory]
    [InlineData("Keyboard/KeyW", false)]
    [InlineData("Keyboard/MissingPart", true)]
    public void InlinePartsTableIsParsed(string up, bool invalid)
    {
        string asset =
            "type = \"acacia.input.inputactionmap\"\n"
            + """maps = { "Game.play" = { actions = { Move = { type = "Vector2", bindings = [{ """
            + $$"""composite = "Directions", parts = { up = "{{up}}", down = "Keyboard/KeyS", """
            + """left = "Keyboard/KeyA", right = "Keyboard/KeyD" } }] } } } }""";
        var (output, diagnostics) = RunInputDiagnosticGenerator(
            new InMemoryAdditionalText("/project/PlayerControls.acaciadata", asset)
        );
        if (invalid)
            Assert.Contains(diagnostics, d => d.Severity == DiagnosticSeverity.Error && d.GetMessage().Contains(up));
        else
        {
            Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
            Assert.DoesNotContain(output.GetDiagnostics(TestContext.Current.CancellationToken), d =>
                d.Severity == DiagnosticSeverity.Error
            );
            Assert.NotNull(output.GetTypeByMetadataName("Demo.PlayerControls+Game_playActions"));
        }
    }

    [Fact]
    public void InlineSchemesAndQuotedKeysAreParsed()
    {
        var (output, diagnostics) = RunInputDiagnosticGenerator(
            new InMemoryAdditionalText(
                "/project/settings/project/input.acaciadata",
                """
type = "acacia.input.inputsettings"
[input]
schemes = { KeyboardMouse = { requires = ["Keyboard"], default = true } }
"""
            ),
            new InMemoryAdditionalText(
                "/project/PlayerControls.acaciadata",
                """
'type' = 'acacia.input.inputactionmap'
[maps.'Game.play'.actions.'Jump']
type = 'Button'
bindings = [{ path = 'Keyboard/Space', scheme = 'KeyboardMouse' }]
"""
            )
        );
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(output.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );
        Assert.NotNull(output.GetTypeByMetadataName("Demo.PlayerControls+Game_playActions"));
        INamedTypeSymbol schemes = Assert.IsAssignableFrom<INamedTypeSymbol>(
            output.GetTypeByMetadataName("Demo.ControlSchemes")
        );
        Assert.Single(schemes.GetMembers("KeyboardMouse").OfType<IPropertySymbol>());
    }

    [Fact]
    public void KeywordMapFrameIsAValidRpcParameter()
    {
        Compilation output = RunInputAndNetworkingGenerators(
            FrameRpcScript.Replace("GameplayFrame", "classFrame"),
            FixedStepAsset.Replace("maps.Gameplay", "maps.class"),
            out var diagnostics
        );
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(output.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );
    }

    [Fact]
    public void KeywordCustomValueNamesAreEscaped()
    {
        var (output, diagnostics) = RunInputDiagnosticGenerator(
            new InMemoryAdditionalText(
                "/project/PlayerControls.acaciadata",
                """
type = "acacia.input.inputactionmap"
[valueTypes.class]
fields = [{ name = "return", type = "float" }]
[maps.Gameplay.actions.event]
type = "PassThrough"
value = "class"
"""
            )
        );
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(output.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );
        Assert.NotNull(output.GetTypeByMetadataName("Demo.PlayerControls+class"));
    }

    private static string BoundJump(string binding) =>
        GameplayJumpAsset + "\n[[maps.Gameplay.actions.Jump.bindings]]\n" + binding + "\n";

    private static void AssertInputAssetError(string asset, string detail)
    {
        var (_, diagnostics) = RunInputDiagnosticGenerator(
            new InMemoryAdditionalText("/project/PlayerControls.acaciadata", asset)
        );
        Diagnostic error = Assert.Single(diagnostics.Where(d => d.Severity == DiagnosticSeverity.Error));
        Assert.Contains(detail, error.GetMessage(), StringComparison.Ordinal);
        Assert.Equal("/project/PlayerControls.acaciadata", error.Location.GetLineSpan().Path);
    }

    private static (Compilation Output, ImmutableArray<Diagnostic> Diagnostics) RunInputDiagnosticGenerator(
        params InMemoryAdditionalText[] assets
    )
    {
        var files = assets
            .Append(new InMemoryAdditionalText("/engine/input/Keyboard.acaciadata", DiagnosticKeyboardLayout))
            .Cast<AdditionalText>()
            .ToImmutableArray();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "InputDiagnosticsTest",
            references: PlatformReferences(),
            options: new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );
        var options = new Dictionary<string, string> { ["build_property.RootNamespace"] = "Demo" };
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new InputActionsGenerator().AsSourceGenerator() },
            additionalTexts: files,
            optionsProvider: new TestAnalyzerConfigOptionsProvider(options)
        );
        driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation output, out var diagnostics);
        return (output, diagnostics);
    }
}
