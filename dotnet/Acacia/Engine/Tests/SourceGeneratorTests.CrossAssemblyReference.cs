using System.Collections.Immutable;
using System.Text;
using System.Text.Json;
using Acacia.Engine.CompilerServices;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.Emit;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A <c>[Reference]</c> field accepts implementations declared in a referenced assembly:
/// public, <c>[Serializable]</c>, constructible classes, stored through their public fields.
/// The libraries here are referenced as compiled images, the way a build references them,
/// so <c>[Serializable]</c> and <c>[NonSerialized]</c> reach the generator only as metadata flags.
/// </summary>
public partial class SourceGeneratorTests
{
    private const string AbilityLibrary = """
        using System;
        using Acacia.Engine;
        using Acacia.Engine.CompilerServices;

        namespace Library
        {
            public interface IAbility { }

            [Serializable]
            public class Slash : IAbility
            {
                public int Damage;
                [SerializeField] internal int Secret;
                [NonSerialized] public int Cache;
                public readonly int Fixed;
            }

            [Serializable]
            public sealed class Heavy : Slash { public float Weight; }

            [Serializable]
            public sealed class Silent : IAbility { [SerializeField] internal int Secret; }

            [Serializable]
            internal sealed class Hidden : IAbility { public int Value; }

            public sealed class Plain : IAbility { public int Value; }

            [Serializable]
            public abstract class Template : IAbility { public int Value; }

            [Serializable]
            public sealed class Woven : IAbility, IAcaciaReferenceObject
            {
                public int Value;
                public Acacia.Engine.CompilerServices.ReferenceTypeId AcaciaReferenceTypeId => new(0);
                public Acacia.Engine.CompilerServices.ReferenceLayoutId AcaciaReferenceLayoutId => new(0);
                public ReferenceAttachment AcaciaReferenceAttachment => default;
                public void CaptureAcaciaReferencePayload(
                    Acacia.Engine.CompilerServices.AcaciaReferencePayloadWriter writer) { }
                public void ClearAcaciaReferenceScratch() { }
                public void BindAcaciaReference(
                    Entity entity,
                    Acacia.Engine.CompilerServices.ReferenceTableOwnerId tableOwnerId,
                    Acacia.Engine.CompilerServices.ReferenceId referenceId,
                    Acacia.Engine.CompilerServices.ReferenceTypeId typeId,
                    Acacia.Engine.CompilerServices.ReferenceLayoutId layoutId) { }
                public void InvalidateAcaciaReference(
                    Entity entity,
                    Acacia.Engine.CompilerServices.ReferenceTableOwnerId tableOwnerId,
                    Acacia.Engine.CompilerServices.ReferenceId referenceId,
                    Acacia.Engine.CompilerServices.ReferenceTypeId typeId,
                    Acacia.Engine.CompilerServices.ReferenceLayoutId layoutId) { }
            }

            [Serializable]
            public struct Stats
            {
                public int Shown;
                [NonSerialized] public int Skipped;
            }
        }
        """;

    [Fact]
    public void CrossAssemblyReference_ListsPublicSerializableImplementationsFromReferencedAssemblies()
    {
        const string source = """
            using System;
            using Acacia.Engine;

            namespace Game
            {
                [Serializable]
                public sealed class Parry : Library.IAbility { public int Window; }

                public partial class Hero : AcaciaScript
                {
                    [Reference] public Library.IAbility? Ability;
                }
            }
            """;

        GeneratorRunResult result = RunBehaviourGeneratorWithImages(
            source,
            new[] { CompileLibraryImage("AbilityLibrary", AbilityLibrary) },
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );

        AssertNoErrors(diagnostics, output);
        using JsonDocument manifest = EcsManifestDocument(result);
        JsonElement contract = Assert
            .Single(
                Assert
                    .Single(manifest.RootElement.GetProperty("types").EnumerateArray())
                    .GetProperty("fixedFields")
                    .EnumerateArray()
            )
            .GetProperty("referenceContract");
        string[] expected = { "Game.Parry", "Library.Heavy", "Library.Silent", "Library.Slash" };
        Assert.Equal(
            expected,
            contract
                .GetProperty("implementers")
                .EnumerateArray()
                .Select(implementer => implementer.GetProperty("fullName").GetString())
        );
        Dictionary<string, string?[]> stored = manifest
            .RootElement.GetProperty("referenceTypes")
            .EnumerateArray()
            .ToDictionary(
                type => type.GetProperty("fullName").GetString()!,
                type =>
                    type.GetProperty("fixedFields")
                        .EnumerateArray()
                        .Select(field => field.GetProperty("name").GetString())
                        .ToArray()
            );
        Assert.Equal(expected, stored.Keys.Order(StringComparer.Ordinal));
        Assert.Equal(new[] { "Damage" }, stored["Library.Slash"]);
        Assert.Equal(new[] { "Damage", "Weight" }, stored["Library.Heavy"]);
        Assert.Empty(stored["Library.Silent"]);
    }

    [Fact]
    public void CrossAssemblyReference_ReadsSerializableAndNonSerializedFlagsFromMetadata()
    {
        const string source = """
            using Acacia.Engine;

            namespace Game
            {
                public partial class Hero : AcaciaScript
                {
                    public Library.Stats Stats;
                }
            }
            """;

        GeneratorRunResult result = RunBehaviourGeneratorWithImages(
            source,
            new[] { CompileLibraryImage("AbilityLibrary", AbilityLibrary) },
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );

        AssertNoErrors(diagnostics, output);
        Assert.Equal(new[] { "Stats.Shown" }, EcsFieldNames(result, "fixedFields"));
    }

    [Fact]
    public void CrossAssemblyReference_RegistersTheForeignImplementationsTheConsumerUses()
    {
        GeneratorRunResult result = RunBehaviourGeneratorWithImages(
            HeroWithAbility,
            new[] { CompileLibraryImage("AbilityLibrary", AbilityLibrary) },
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );

        AssertNoErrors(diagnostics, output);
        string registration = Assert
            .Single(result.GeneratedSources, generated => generated.HintName == "ReferenceFactoryRegistration.g.cs")
            .SourceText.ToString();
        foreach (string name in new[] { "Library.Heavy", "Library.Silent", "Library.Slash" })
        {
            ulong typeId = XxHash64.Hash(Encoding.UTF8.GetBytes(name));
            Assert.Contains(
                $"ScriptReferenceRuntime.RegisterFactory<global::{name}>(0x{typeId:X16}UL, Type_{typeId:X16}, \"{name}"
                    + "\",",
                registration,
                StringComparison.Ordinal
            );
        }
    }

    [Fact]
    public void CrossAssemblyReference_RejectsOneCanonicalNameDeclaredByTwoAssemblies()
    {
        const string contracts = """
            namespace Library
            {
                public interface IAbility { }
            }
            """;
        const string pack = """
            using System;

            namespace Library
            {
                [Serializable]
                public sealed class Dup : IAbility { public int Value; }
            }
            """;
        MetadataReference contractImage = CompileLibraryImage("AbilityContracts", contracts);

        RunBehaviourGeneratorWithImages(
            HeroWithAbility,
            new[]
            {
                contractImage,
                CompileLibraryImage("AbilityPackA", pack, contractImage),
                CompileLibraryImage("AbilityPackB", pack, contractImage),
            },
            out _,
            out ImmutableArray<Diagnostic> diagnostics
        );

        Diagnostic error = Assert.Single(diagnostics, diagnostic =>
            diagnostic.Id == "ACACIA013" && diagnostic.GetMessage().Contains("Library.Dup", StringComparison.Ordinal)
        );
        Assert.Equal(DiagnosticSeverity.Error, error.Severity);
        Assert.Contains("AbilityPackA", error.GetMessage(), StringComparison.Ordinal);
        Assert.Contains("AbilityPackB", error.GetMessage(), StringComparison.Ordinal);
    }

    private const string HeroWithAbility = """
        using Acacia.Engine;

        namespace Game
        {
            public partial class Hero : AcaciaScript
            {
                [Reference] public Library.IAbility? Ability;
            }
        }
        """;

    private static JsonDocument EcsManifestDocument(GeneratorRunResult result)
    {
        string manifest = Assert
            .Single(result.GeneratedSources, generated => generated.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        return JsonDocument.Parse(ExtractGeneratedConstString(manifest, "Json"));
    }

    /// <summary>Compiles <paramref name="source"/> to an image and references it as metadata.</summary>
    private static MetadataReference CompileLibraryImage(
        string assemblyName,
        string source,
        params MetadataReference[] references
    )
    {
        CSharpCompilation library = CSharpCompilation.Create(
            assemblyName,
            new[] { CSharpSyntaxTree.ParseText(source) },
            PlatformReferences().Concat(references),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithNullableContextOptions(
                NullableContextOptions.Enable
            )
        );
        using var image = new MemoryStream();
        EmitResult emitted = library.Emit(image, cancellationToken: TestContext.Current.CancellationToken);
        Assert.True(emitted.Success, string.Join("\n", emitted.Diagnostics));
        return MetadataReference.CreateFromImage(image.ToArray());
    }

    private static GeneratorRunResult RunBehaviourGeneratorWithImages(
        string userCode,
        IEnumerable<MetadataReference> libraries,
        out Compilation outputCompilation,
        out ImmutableArray<Diagnostic> diagnostics,
        string assemblyName = "LibraryConsumer"
    )
    {
        CSharpCompilation compilation = CSharpCompilation.Create(
            assemblyName,
            new[] { CSharpSyntaxTree.ParseText(userCode) },
            PlatformReferences().Concat(libraries),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
                .WithAllowUnsafe(true)
                .WithNullableContextOptions(NullableContextOptions.Enable)
        );
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() }
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out outputCompilation, out diagnostics);
        return Assert.Single(driver.GetRunResult().Results);
    }
}
