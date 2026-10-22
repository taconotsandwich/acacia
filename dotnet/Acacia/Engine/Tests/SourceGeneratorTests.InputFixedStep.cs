using System.Collections.Immutable;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    private const string FixedStepAsset = """
type = "InputActionMapAsset"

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
            new InMemoryAdditionalText("/project/Assets/Input/PlayerControls.acaciadata", FixedStepAsset));

        Assert.DoesNotContain(diagnostics, d => d.Id == "ACACIA801");
        INamedTypeSymbol frame = Assert.IsAssignableFrom<INamedTypeSymbol>(
            output.GetTypeByMetadataName("Demo.PlayerControls+GameplayFrame"));
        Assert.Equal(TypeKind.Struct, frame.TypeKind);
        Assert.True(frame.IsReadOnly);
        Assert.True(frame.IsUnmanagedType);
        Assert.Contains(frame.GetAttributes(), a => a.AttributeClass?.Name == "StructLayoutAttribute");
        IMethodSymbol constructor = Assert.Single(frame.InstanceConstructors, c => c.Parameters.Length > 0);
        Assert.Equal(
            new[] { "tick uint", "fixed InputButtonState", "jump InputButtonState", "move Vector2", "throttle float" },
            constructor.Parameters.Select(p => $"{p.Name} {p.Type.Name switch { "UInt32" => "uint", "Single" => "float", var name => name }}"));
        Assert.Equal(
            new[] { "Tick", "Fixed", "Jump", "Move", "Throttle" },
            frame.GetMembers().OfType<IPropertySymbol>().Select(p => p.Name));

        INamedTypeSymbol handler = Assert.IsAssignableFrom<INamedTypeSymbol>(
            output.GetTypeByMetadataName("Demo.PlayerControls+GameplayFrameHandler"));
        IParameterSymbol frameParameter = Assert.Single(handler.DelegateInvokeMethod!.Parameters);
        Assert.Equal(RefKind.In, frameParameter.RefKind);
        Assert.True(SymbolEqualityComparer.Default.Equals(frame, frameParameter.Type));

        INamedTypeSymbol actions = Assert.IsAssignableFrom<INamedTypeSymbol>(
            output.GetTypeByMetadataName("Demo.PlayerControls+GameplayActions"));
        IEventSymbol fixedStep = Assert.Single(actions.GetMembers("FixedStep").OfType<IEventSymbol>());
        Assert.True(SymbolEqualityComparer.Default.Equals(handler, fixedStep.Type));
        Assert.Equal(Accessibility.Public, fixedStep.DeclaredAccessibility);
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
        string asset = GameplayJumpAsset + $"""

[maps.Gameplay.actions.{action}]
type = "{type}"

[maps.Menu.actions.Confirm]
type = "Button"
""";

        Compilation output = RunInputActionsGenerator(
            "Demo",
            "internal static class Consumer { }",
            out ImmutableArray<Diagnostic> diagnostics,
            new InMemoryAdditionalText("/project/Assets/Input/PlayerControls.acaciadata", asset));

        INamedTypeSymbol actions = Assert.IsAssignableFrom<INamedTypeSymbol>(
            output.GetTypeByMetadataName("Demo.PlayerControls+GameplayActions"));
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
