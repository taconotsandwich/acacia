using System.Collections.Immutable;
using System.Text.Json;
using System.Reflection;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void EveryBuiltInScriptDeclaresAnEditorIcon()
    {
        Type[] scripts = typeof(AcaciaScript).Assembly.GetTypes()
            .Where(type => !type.IsAbstract && type.IsSubclassOf(typeof(AcaciaScript)))
            .ToArray();
        Assert.NotEmpty(scripts);
        foreach (Type script in scripts)
        {
            IconAttribute icon = Assert.IsType<IconAttribute>(
                script.GetCustomAttribute<IconAttribute>(inherit: false));
            Assert.NotNull(EditorIcons.Name(icon.Icon));
        }
    }

    [Fact]
    public void Icon_UsesEditorNamesAndScriptDefault()
    {
        const string code = """
            using Acacia.Engine;
            [Icon(EditorIcons.Camera)]
            public class CameraScript : AcaciaScript { }
            public class PlainScript : AcaciaScript { }
            public class DerivedScript : CameraScript { }
            """;
        GeneratorRunResult result = RunBehaviourGenerator(
            code, out Compilation output, out ImmutableArray<Diagnostic> diagnostics);
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(output.GetDiagnostics(TestContext.Current.CancellationToken), d => d.Severity == DiagnosticSeverity.Error);
        Dictionary<string, JsonElement> descriptors = DescriptorComponents(result);
        Assert.Equal(EditorIcons.Camera, descriptors["CameraScript"].GetProperty("icon").GetString());
        Assert.Equal(EditorIcons.Script, descriptors["PlainScript"].GetProperty("icon").GetString());
        Assert.Equal(EditorIcons.Script, descriptors["DerivedScript"].GetProperty("icon").GetString());
    }
}
