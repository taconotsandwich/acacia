using System;
using System.IO;
using System.Reflection;
using System.Runtime.Loader;
using System.Text;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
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
            type = "InputActionMapAsset"
            [maps.{map}]
            {id}
            [maps.{map}.actions.Jump]
            type = "Button"
            """;
        CSharpCompilation compilation = CSharpCompilation.Create(
            "InputMapIdentity_" + map,
            new[] { CSharpSyntaxTree.ParseText("namespace InputIdentityFixture { }") },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new InputActionsGenerator().AsSourceGenerator() },
            additionalTexts: new[] { new InMemoryAdditionalText("/tmp/input-identity.acaciadata", asset) });
        driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation output, out var diagnostics);
        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);

        var context = new AssemblyLoadContext("InputMapIdentity_" + map, isCollectible: true);
        try
        {
            Assembly assembly = context.LoadFromStream(new MemoryStream(EmitImage(output)));
            Type generated = assembly.GetType("Acacia.Engine.Actions+" + map, throwOnError: true)!;
            var handle = Assert.IsType<InputActionMap>(generated.GetProperty("Map")!.GetValue(null));
            Assert.Equal(map, handle.Name);
            Assert.Equal(XxHash64.Hash(Encoding.UTF8.GetBytes("Gameplay")), handle.Id);
            var original = new InputActionMap(handle.Id, "Gameplay");
            Assert.Equal(original, handle);
            Assert.Equal(original.GetHashCode(), handle.GetHashCode());
        }
        finally
        {
            context.Unload();
        }
    }
}
