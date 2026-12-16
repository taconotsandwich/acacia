#nullable enable

using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.Loader;
using System.Text.Json;
using Acacia.Engine.Behavior;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>What one [BehaviorTaskType] declaration produces: diagnostics, registration, and the manifest.</summary>
public class BehaviorTaskGeneratorTests
{
    private const string Usings = "using Acacia.Engine;\nusing Acacia.Engine.Behavior;\n";

    private const string Tick =
        "protected override LayerStatus Tick(BehaviorTaskContext context) => LayerStatus.Running;";

    private static readonly MetadataReference[] ReferenceSet =
    [
        .. TrustedPlatformReferences.Framework,
        MetadataReference.CreateFromFile(typeof(BehaviorTask).Assembly.Location),
    ];

    private static IEnumerable<MetadataReference> References() => ReferenceSet;

    private static (GeneratorDriverRunResult Result, Compilation Output) Run(
        string source,
        string assemblyName = "BehaviorTaskGeneratorTestAssembly"
    )
    {
        CSharpCompilation compilation = CSharpCompilation.Create(
            assemblyName,
            new[] { CSharpSyntaxTree.ParseText(Usings + source) },
            References(),
            new CSharpCompilationOptions(
                OutputKind.DynamicallyLinkedLibrary,
                nullableContextOptions: NullableContextOptions.Enable
            )
        );
        GeneratorDriver driver = CSharpGeneratorDriver.Create(new LeafBindingGenerator().AsSourceGenerator());
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation output, out _);
        return (driver.GetRunResult(), output);
    }

    private static string? Generated(GeneratorDriverRunResult result, string hintName) =>
        result
            .Results[0]
            .GeneratedSources.Where(source => source.HintName == hintName)
            .Select(source => source.SourceText.ToString())
            .SingleOrDefault();

    private static string ManifestJson(GeneratorDriverRunResult result)
    {
        string source = Generated(result, "BehaviorTaskManifest.g.cs")!;
        VariableDeclaratorSyntax field = CSharpSyntaxTree
            .ParseText(source)
            .GetRoot()
            .DescendantNodes()
            .OfType<VariableDeclaratorSyntax>()
            .Single(candidate => candidate.Identifier.ValueText == "Json");
        return Assert.IsType<string>(Assert.IsType<LiteralExpressionSyntax>(field.Initializer?.Value).Token.Value);
    }

    private static void AssertCompiles(Compilation output)
    {
        Assert.Empty(output.GetDiagnostics().Where(diagnostic => diagnostic.Severity == DiagnosticSeverity.Error));
    }

    private static byte[] Emit(Compilation output)
    {
        using var stream = new MemoryStream();
        var emitted = output.Emit(stream);
        Assert.True(emitted.Success, string.Join("\n", emitted.Diagnostics));
        return stream.ToArray();
    }

    private static Assembly Load(AssemblyLoadContext context, byte[] image)
    {
        using var stream = new MemoryStream(image, writable: false);
        Assembly assembly = context.LoadFromStream(stream);
        RuntimeHelpers.RunModuleConstructor(assembly.ManifestModule.ModuleHandle);
        return assembly;
    }

    public static TheoryData<string, string> InvalidDeclarations() =>
        new()
        {
            { "ACACIA204", "[BehaviorTaskType(\"a.b\")] public sealed class NotATask { }" },
            {
                "ACACIA204",
                $"[BehaviorTaskType(\"a.b\")] public abstract class AbstractTask : BehaviorTask {{ {Tick} }}"
            },
            {
                "ACACIA204",
                $"[BehaviorTaskType(\"a.b\")] public sealed class GenericTask<T> : BehaviorTask {{ {Tick} }}"
            },
            {
                "ACACIA204",
                $"public class Holder {{ [BehaviorTaskType(\"a.b\")] private sealed class HiddenTask : BehaviorTask {{ "
                    + $"{Tick} }} }}"
            },
            {
                "ACACIA204",
                $"[BehaviorTaskType(\"a.b\")] public sealed class NoCtorTask : BehaviorTask {{ public NoCtorTask(int "
                    + $"value) {{ }} {Tick} }}"
            },
            { "ACACIA205", $"[BehaviorTaskType(\"\")] public sealed class EmptyIdTask : BehaviorTask {{ {Tick} }}" },
            {
                "ACACIA205",
                $"[BehaviorTaskType(\".a\")] public sealed class LeadingDotTask : BehaviorTask {{ {Tick} }}"
            },
            {
                "ACACIA205",
                $"[BehaviorTaskType(\"a b\")] public sealed class SpacedIdTask : BehaviorTask {{ {Tick} }}"
            },
            {
                "ACACIA205",
                $"[BehaviorTaskType(\"a.b\")] public sealed class FirstTask : BehaviorTask {{ {Tick} }} "
                    + $"[BehaviorTaskType(\"a.b\")] public sealed class SecondTask : BehaviorTask {{ {Tick} }}"
            },
            {
                "ACACIA206",
                $"public struct Mutable {{ public int X; }} [BehaviorTaskType(\"a.b\")] public sealed class "
                    + $"PlainStructTask : BehaviorTask<Mutable> {{ {Tick} }}"
            },
            {
                "ACACIA206",
                "public record struct NotReadonly(int X); [BehaviorTaskType(\"a.b\")] public sealed class "
                    + $"NotReadonlyTask : BehaviorTask<NotReadonly> {{ {Tick} }}"
            },
            {
                "ACACIA206",
                "public readonly record struct NoFields(); [BehaviorTaskType(\"a.b\")] public sealed class "
                    + $"NoFieldsTask : BehaviorTask<NoFields> {{ {Tick} }}"
            },
            {
                "ACACIA207",
                "public readonly record struct Bad(double X); [BehaviorTaskType(\"a.b\")] public sealed class "
                    + $"DoubleTask : BehaviorTask<Bad> {{ {Tick} }}"
            },
            {
                "ACACIA207",
                "public readonly record struct Bad(object X); [BehaviorTaskType(\"a.b\")] public sealed class "
                    + $"ObjectTask : BehaviorTask<Bad> {{ {Tick} }}"
            },
            {
                "ACACIA207",
                $"[System.Flags] public enum Mask {{ A = 1 }} public readonly record struct Bad(Mask X); "
                    + $"[BehaviorTaskType(\"a.b\")] public sealed class FlagsTask : BehaviorTask<Bad> {{ {Tick} }}"
            },
            {
                "ACACIA207",
                "public readonly record struct Slot(int Value); public readonly record struct Bad(Slot X); "
                    + $"[BehaviorTaskType(\"a.b\")] public sealed class WrongSlotTask : BehaviorTask<Bad> {{ {Tick} }}"
            },
            {
                "ACACIA208",
                "public readonly record struct Bad(float X = float.NaN); [BehaviorTaskType(\"a.b\")] public sealed "
                    + $"class NanTask : BehaviorTask<Bad> {{ {Tick} }}"
            },
            {
                "ACACIA206",
                "public readonly record struct Bad([BehaviorTaskChoices(\"d\", \"s\")] string X); [BehaviorTaskType(\""
                    + $"a.b\")] public sealed class NoSourceFieldTask : BehaviorTask<Bad> {{ {Tick} }}"
            },
            {
                "ACACIA206",
                "public readonly record struct Bad([BehaviorTaskChoices(\"d\", \"s\", nameof(Y))] string X, string Y = "
                    + "\"\"); [BehaviorTaskType(\"a.b\")] public sealed class SourceNotAnAssetTask : BehaviorTask<Bad> "
                    + $"{{ {Tick} }}"
            },
            {
                "ACACIA206",
                "public readonly record struct Bad([BehaviorTaskChoices(\"d\", \"s\", nameof(Y), Filter = \"f\", "
                    + "FilterFrom = nameof(Y))] string X, AssetRef<BehaviorGraphAsset> Y = default); "
                    + $"[BehaviorTaskType(\"a.b\")] public sealed class TwoFiltersTask : BehaviorTask<Bad> {{ {Tick} }}"
            },
            {
                "ACACIA206",
                "public readonly record struct Bad([BehaviorTaskChoices(\"d\", \"s\", nameof(Y), FilterFrom = \"Nope\")"
                    + "] string X, AssetRef<BehaviorGraphAsset> Y = default); [BehaviorTaskType(\"a.b\")] public "
                    + $"sealed class FilterFromNothingTask : BehaviorTask<Bad> {{ {Tick} }}"
            },
            {
                "ACACIA206",
                $"public readonly record struct Bad([BehaviorTaskClaim(\"g\", With = new[] {{ \"Nope\" }})] string X); "
                    + $"[BehaviorTaskType(\"a.b\")] public sealed class ClaimWithNothingTask : BehaviorTask<Bad> {{ "
                    + $"{Tick} }}"
            },
            {
                "ACACIA206",
                "public readonly record struct Bad([BehaviorTaskClaim(\"g\", HeldWhile = nameof(X))] string X); "
                    + $"[BehaviorTaskType(\"a.b\")] public sealed class HalfHeldTask : BehaviorTask<Bad> {{ {Tick} }}"
            },
            {
                "ACACIA206",
                $"public enum Mode {{ A }} public readonly record struct Bad([BehaviorTaskClaim(\"g\", HeldWhile = "
                    + "nameof(M), HeldValue = \"Nope\")] string X, Mode M = Mode.A); [BehaviorTaskType(\"a.b\")] "
                    + $"public sealed class HeldByNoMemberTask : BehaviorTask<Bad> {{ {Tick} }}"
            },
            {
                "ACACIA206",
                "public readonly record struct Bad([BehaviorTaskClaim(\"g\", ZeroIsFree = true)] string X); "
                    + $"[BehaviorTaskType(\"a.b\")] public sealed class ZeroOnTextTask : BehaviorTask<Bad> {{ {Tick} }}"
            },
        };

    [Theory]
    [MemberData(nameof(InvalidDeclarations))]
    public void AnInvalidDeclaration_IsADiagnostic_AndRegistersNothing(string id, string source)
    {
        GeneratorDriverRunResult result = Run(source).Result;

        Assert.Contains(result.Diagnostics, diagnostic => diagnostic.Id == id);
        Assert.Null(Generated(result, "BehaviorTaskRegistration.g.cs"));
        using JsonDocument manifest = JsonDocument.Parse(ManifestJson(result));
        Assert.Equal(0, manifest.RootElement.GetProperty("tasks").GetArrayLength());
    }

    [Fact]
    public void AnEmptyAssembly_StillEmitsItsManifest()
    {
        GeneratorDriverRunResult result = Run("public sealed class Nothing { }").Result;

        using JsonDocument manifest = JsonDocument.Parse(ManifestJson(result));
        Assert.Empty(manifest.RootElement.GetProperty("tasks").EnumerateArray());
        Assert.Empty(manifest.RootElement.GetProperty("leaves").EnumerateArray());
        Assert.Null(Generated(result, "BehaviorTaskRegistration.g.cs"));
    }

    [Fact]
    public void TheManifest_CarriesWhatAFieldDeclaresForTheEditor()
    {
        (GeneratorDriverRunResult result, Compilation output) = Run(
            $$"""
            namespace Game
            {
                public enum Completion { Immediately, WhenFinished }
                public readonly record struct Slot(uint Value);

                [AssetCatalogType("game.catalog.montage")]
                public sealed class MontageLike : Asset { }

                [BehaviorTaskType("game.bind")]
                public sealed class BindTask : BehaviorTask<BindTask.Config>
                {
                    public readonly record struct Config(
                        [BehaviorTaskChoices(
                            "game.domain", "parameters", nameof(Montage), nameof(Fallback), Filter = "float")]
                        string Parameter,
                        [BehaviorTaskChoices("game.domain", "states", nameof(Montage), FilterFrom = nameof(Parameter))]
                        string State,
                        [BehaviorTaskClaim("montage", With = new[] { nameof(Target) })]
                        AssetRef<MontageLike> Montage = default,
                        AssetRef<BehaviorGraphAsset> Fallback = default,
                        Slot Target = default,
                        [BehaviorTaskClaim(
                            "playback-key",
                            ZeroIsFree = true,
                            HeldWhile = nameof(Completion),
                            HeldValue = nameof(Game.Completion.WhenFinished))]
                        Slot Key = default,
                        Completion Completion = Completion.WhenFinished);
                    {{Tick}}
                }
            }
            """
        );

        Assert.Empty(result.Diagnostics);
        AssertCompiles(output);
        using JsonDocument manifest = JsonDocument.Parse(ManifestJson(result));
        Dictionary<string, JsonElement> fields = manifest
            .RootElement.GetProperty("tasks")[0]
            .GetProperty("fields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);

        Assert.Equal("game.catalog.montage", fields["Montage"].GetProperty("assetType").GetString());
        Assert.Equal(
            """{"domain":"game.domain","source":"parameters","from":["Montage","Fallback"],"filter":"float"}""",
            fields["Parameter"].GetProperty("choices").GetRawText()
        );
        Assert.Equal(
            """{"domain":"game.domain","source":"states","from":["Montage"],"filterFrom":"Parameter"}""",
            fields["State"].GetProperty("choices").GetRawText()
        );
        Assert.Equal("""{"group":"montage","with":["Target"]}""", fields["Montage"].GetProperty("claim").GetRawText());
        Assert.Equal(
            """{"group":"playback-key","heldWhile":"Completion","heldValue":"WhenFinished","zeroIsFree":true}""",
            fields["Key"].GetProperty("claim").GetRawText()
        );
        Assert.False(fields["Fallback"].TryGetProperty("choices", out _));
        Assert.False(fields["Fallback"].TryGetProperty("claim", out _));
    }

    [Fact]
    public void TheManifest_DescribesEveryFieldKind()
    {
        (GeneratorDriverRunResult result, Compilation output) = Run(
            $$"""
            namespace Game
            {
                public enum Mode { A, B }
                public readonly record struct Slot(uint Value);

                [BehaviorTaskType("game.play", Category = "Animation", Tooltip = "Plays a thing.")]
                public sealed class PlayTask : BehaviorTask<PlayTask.Config>
                {
                    public readonly record struct Config(
                        AssetRef<BehaviorGraphAsset> Clip,
                        Slot Target,
                        float Speed = 1.5f,
                        Mode Mode = Mode.B,
                        Slot Optional = default,
                        string Label = "x",
                        string? Note = null,
                        bool Loop = true,
                        int Count = 3,
                        AssetRef<BehaviorGraphAsset> Fallback = default);
                    {{Tick}}
                }

                [BehaviorTaskType("game.wait")]
                public sealed class WaitTask : BehaviorTask
                {
                    {{Tick}}
                }
            }
            """
        );

        Assert.Empty(result.Diagnostics);
        AssertCompiles(output);
        using JsonDocument manifest = JsonDocument.Parse(ManifestJson(result));
        JsonElement root = manifest.RootElement;
        JsonElement play = root.GetProperty("tasks")[0];
        Assert.Equal("game.play", play.GetProperty("id").GetString());
        Assert.Equal("Game.PlayTask", play.GetProperty("fullName").GetString());
        Assert.Equal("Animation", play.GetProperty("category").GetString());
        Assert.Equal("Plays a thing.", play.GetProperty("tooltip").GetString());

        Dictionary<string, JsonElement> fields = play.GetProperty("fields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);
        Assert.Equal(
            new[] { "Clip", "Target", "Speed", "Mode", "Optional", "Label", "Note", "Loop", "Count", "Fallback" },
            play.GetProperty("fields").EnumerateArray().Select(field => field.GetProperty("name").GetString())
        );

        Assert.Equal("assetRef", fields["Clip"].GetProperty("kind").GetString());
        Assert.Equal("BehaviorGraphAsset", fields["Clip"].GetProperty("assetType").GetString());
        Assert.True(fields["Clip"].GetProperty("required").GetBoolean());
        Assert.False(fields["Clip"].TryGetProperty("default", out _));
        Assert.Equal("identifier", fields["Target"].GetProperty("kind").GetString());
        Assert.Equal("Game.Slot", fields["Target"].GetProperty("identifierType").GetString());
        Assert.True(fields["Target"].GetProperty("required").GetBoolean());
        Assert.Equal("float", fields["Speed"].GetProperty("kind").GetString());
        Assert.False(fields["Speed"].GetProperty("required").GetBoolean());
        Assert.Equal(1.5, fields["Speed"].GetProperty("default").GetDouble());
        Assert.Equal("choice", fields["Mode"].GetProperty("kind").GetString());
        Assert.Equal("Game.Mode", fields["Mode"].GetProperty("enumType").GetString());
        Assert.Equal(
            new[] { "A", "B" },
            fields["Mode"].GetProperty("values").EnumerateArray().Select(value => value.GetString())
        );
        Assert.Equal("B", fields["Mode"].GetProperty("default").GetString());
        Assert.Equal(0u, fields["Optional"].GetProperty("default").GetUInt32());
        Assert.Equal("x", fields["Label"].GetProperty("default").GetString());
        Assert.Equal(JsonValueKind.Null, fields["Note"].GetProperty("default").ValueKind);
        Assert.True(fields["Loop"].GetProperty("default").GetBoolean());
        Assert.Equal(3, fields["Count"].GetProperty("default").GetInt32());
        Assert.Equal(JsonValueKind.Null, fields["Fallback"].GetProperty("default").ValueKind);

        JsonElement wait = root.GetProperty("tasks")[1];
        Assert.Equal("game.wait", wait.GetProperty("id").GetString());
        Assert.Equal(JsonValueKind.Null, wait.GetProperty("category").ValueKind);
        Assert.Equal(0, wait.GetProperty("fields").GetArrayLength());
    }

    [Fact]
    public void TheManifest_ListsMethodLeavesFromTheSameDeclarations()
    {
        (GeneratorDriverRunResult result, Compilation output) = Run(
            """
            namespace Game
            {
                public partial class BrainLeaves
                {
                    [Condition(Category = "Sense", Tooltip = "On the floor.")] public bool IsGrounded() => true;
                    [Task] public LayerStatus Hold() => LayerStatus.Running;
                    [Action] public void Fire() { }
                }
            }
            """
        );

        AssertCompiles(output);
        using JsonDocument manifest = JsonDocument.Parse(ManifestJson(result));
        Assert.Equal(0, manifest.RootElement.GetProperty("tasks").GetArrayLength());
        Dictionary<string, JsonElement> leaves = manifest
            .RootElement.GetProperty("leaves")
            .EnumerateArray()
            .ToDictionary(leaf => leaf.GetProperty("name").GetString()!);
        Assert.Equal(3, leaves.Count);
        Assert.Equal("Game.BrainLeaves", leaves["IsGrounded"].GetProperty("owner").GetString());
        Assert.Equal("condition", leaves["IsGrounded"].GetProperty("kind").GetString());
        Assert.Equal("Sense", leaves["IsGrounded"].GetProperty("category").GetString());
        Assert.Equal("On the floor.", leaves["IsGrounded"].GetProperty("tooltip").GetString());
        Assert.Contains(
            "IsGrounded",
            leaves["IsGrounded"].GetProperty("signature").GetString(),
            StringComparison.Ordinal
        );
        Assert.Equal("task", leaves["Hold"].GetProperty("kind").GetString());
        Assert.Equal("action", leaves["Fire"].GetProperty("kind").GetString());
    }

    private static byte[] CompileRegisteredTask(string id)
    {
        (GeneratorDriverRunResult result, Compilation output) = Run(
            $$"""
            [BehaviorTaskType("{{id}}")]
            public sealed class LoadedTask : BehaviorTask
            {
                {{Tick}}
            }
            """
        );
        Assert.Empty(result.Diagnostics);
        return Emit(output);
    }

    [Fact]
    public void AGameplayAssembly_RegistersOnLoad_AndReleasesWithItsContext()
    {
        const string id = "test.generated.gameplay";
        byte[] image = CompileRegisteredTask(id);
        var context = new AssemblyLoadContext("BehaviorTaskGameplay", isCollectible: true);

        Load(context, image);
        Assert.True(BehaviorTaskRegistry.TryGet(id, out BehaviorTaskType? registered));
        Assert.Equal("LoadedTask", registered!.TaskType.Name);

        BehaviorTaskRegistry.ReleaseGameplayAssembly(new AssemblyLoadContext("Unrelated", isCollectible: true));
        Assert.True(BehaviorTaskRegistry.TryGet(id, out _));

        BehaviorTaskRegistry.ReleaseGameplayAssembly(context);
        Assert.False(BehaviorTaskRegistry.TryGet(id, out _));
        context.Unload();
    }

    [Fact]
    public void AReloadedGameplayAssembly_RegistersAgainAfterTheRelease()
    {
        const string id = "test.generated.reload";
        byte[] image = CompileRegisteredTask(id);
        var first = new AssemblyLoadContext("BehaviorTaskFirst", isCollectible: true);
        Load(first, image);
        BehaviorTaskRegistry.ReleaseGameplayAssembly(first);
        first.Unload();

        var second = new AssemblyLoadContext("BehaviorTaskSecond", isCollectible: true);
        Assembly reloaded = Load(second, image);

        Assert.True(BehaviorTaskRegistry.TryGet(id, out BehaviorTaskType? registered));
        Assert.Same(reloaded, registered!.TaskType.Assembly);
        BehaviorTaskRegistry.ReleaseGameplayAssembly(second);
        second.Unload();
    }

    [Fact]
    public void AnEditorPluginLoad_RegistersNothing()
    {
        const string id = "test.generated.plugin";
        byte[] image = CompileRegisteredTask(id);
        var context = new AssemblyLoadContext("BehaviorTaskPlugin", isCollectible: true);

        using (ScriptRuntime.EnterEditorPluginContext())
        {
            Load(context, image);
        }

        Assert.False(BehaviorTaskRegistry.TryGet(id, out _));
        context.Unload();
    }

    [Fact]
    public void TheEngineAssembly_RegistersItsTasksWhateverContextFirstLoadsIt()
    {
        string source = $$"""
            [BehaviorTaskType("engine.task")]
            public sealed class EngineTask : BehaviorTask
            {
                {{Tick}}
            }
            """;

        string engine = Generated(Run(source, assemblyName: "Acacia.Engine").Result, "BehaviorTaskRegistration.g.cs")!;
        string gameplay = Generated(Run(source).Result, "BehaviorTaskRegistration.g.cs")!;

        Assert.DoesNotContain("IsInEditorPluginContext", engine, StringComparison.Ordinal);
        Assert.Contains("IsInEditorPluginContext", gameplay, StringComparison.Ordinal);
    }

    [Fact]
    public void TheFixtureAssembly_RegisteredItsDeclaredTasks()
    {
        Assert.True(BehaviorTaskRegistry.TryGet("test.recording", out BehaviorTaskType? recording));
        Assert.Equal(typeof(RecordingTask), recording!.TaskType);
        Assert.True(BehaviorTaskRegistry.TryGet("test.bare", out BehaviorTaskType? bare));
        Assert.Equal(typeof(BareTask), bare!.TaskType);
    }
}
