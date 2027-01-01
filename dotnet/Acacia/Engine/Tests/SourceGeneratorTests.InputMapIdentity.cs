using System.Reflection;
using System.Runtime.Loader;
using System.Text;
using Acacia.Engine.Input;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Theory]
    [InlineData("Gameplay", "")]
    [InlineData("Movement", "id = \"Gameplay\"")]
    public void InputActionsGenerator_MapIdentitySurvivesAnAuthoredRename(string map, string id)
    {
        string asset = $"""
            type = "acacia.input.inputactionmap"
            [maps.{map}]
            {id}
            [maps.{map}.actions.Jump]
            type = "Button"
            """;
        Compilation output = RunInputActionsGenerator(
            "Demo",
            "namespace InputIdentityFixture { }",
            new InMemoryAdditionalText("/project/Assets/Input/IdentityControls.acaciadata", asset)
        );

        var context = new AssemblyLoadContext("InputMapIdentity_" + map, isCollectible: true);
        try
        {
            Assembly assembly = context.LoadFromStream(new MemoryStream(EmitImage(output)));
            Type generated = assembly.GetType("Demo.IdentityControls+Maps", throwOnError: true)!;
            var handle = Assert.IsType<InputActionMap>(generated.GetProperty(map)!.GetValue(null));
            Assert.Equal(map, handle.Name);
            Assert.Equal(XxHash64.Hash(Encoding.UTF8.GetBytes("Gameplay")), handle.Id.Value);
            var original = new InputActionMap(handle.Id.Value, "Gameplay");
            Assert.Equal(original, handle);
            Assert.Equal(original.GetHashCode(), handle.GetHashCode());
        }
        finally
        {
            context.Unload();
        }
    }
}
