using System.Reflection;
using System.Runtime.Loader;
using Acacia.Engine.Input;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    /// Declared out of alphabetical order, so the generated order can only
    /// come from the file. The asset proves the schemes are read once per
    /// project, not per input asset.
    private const string SchemeSettings = """
type = "acacia.input.inputsettings"
log_capacity = 120

[input.schemes.Touch]
requires = ["TouchScreen"]

[input.schemes."keyboard_mouse"]
requires = ["Keyboard", "Mouse"]

[input.schemes.Gamepad]
requires = ["Gamepad"]
default = true # chosen until a device picks another
""";

    [Fact]
    public void ControlSchemesListsTheSettingsSchemesInOrder()
    {
        Compilation output = RunInputActionsGenerator(
            "Demo",
            """
using Acacia.Engine;
using Acacia.Engine.Input;
internal static class Consumer
{
    internal static ControlScheme Pad => Demo.ControlSchemes.Gamepad;
}
""",
            new InMemoryAdditionalText("/project/settings/project/input.acaciadata", SchemeSettings),
            new InMemoryAdditionalText("/project/assets/input/PlayerControls.acaciadata", GameplayJumpAsset)
        );

        INamedTypeSymbol schemes = Assert.IsAssignableFrom<INamedTypeSymbol>(
            output.GetTypeByMetadataName("Demo.ControlSchemes")
        );
        Assert.True(schemes.IsStatic);
        Assert.Equal(
            new[] { "Touch", "KeyboardMouse", "Gamepad" },
            schemes.GetMembers().OfType<IPropertySymbol>().Select(property => property.Name)
        );
        Assert.Single(output.SyntaxTrees, tree => tree.ToString().Contains("class ControlSchemes"));

        var context = new AssemblyLoadContext("ControlSchemesInOrder", isCollectible: true);
        try
        {
            Assembly assembly = context.LoadFromStream(new MemoryStream(EmitImage(output)));
            Type generated = assembly.GetType("Demo.ControlSchemes", throwOnError: true)!;
            string Name(string property) =>
                Assert.IsType<ControlScheme>(generated.GetProperty(property)!.GetValue(null)).Name;
            Assert.Equal("Touch", Name("Touch"));
            Assert.Equal("keyboard_mouse", Name("KeyboardMouse"));
            Assert.Equal("Gamepad", Name("Gamepad"));
        }
        finally
        {
            context.Unload();
        }
    }

    [Fact]
    public void DefaultSchemeIsMarked()
    {
        Compilation output = RunInputActionsGenerator(
            "Demo",
            "namespace SchemeDefaultFixture { }",
            new InMemoryAdditionalText("/project/settings/project/input.acaciadata", SchemeSettings)
        );

        INamedTypeSymbol schemes = Assert.IsAssignableFrom<INamedTypeSymbol>(
            output.GetTypeByMetadataName("Demo.ControlSchemes")
        );
        string Documentation(string property) =>
            schemes.GetMembers(property).Single().GetDocumentationCommentXml() ?? string.Empty;
        Assert.Contains("default", Documentation("Gamepad"));
        Assert.DoesNotContain("default", Documentation("Touch"));
        Assert.DoesNotContain("default", Documentation("KeyboardMouse"));
    }
}
