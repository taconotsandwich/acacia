using System.Collections.Immutable;
using System.Text.Json;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Networking;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void PersistenceGenerator_ReportsUnsupportedFields()
    {
        const string userCode = """
            using Acacia.Engine.Persistence;

            namespace MyGame
            {
                [System.Serializable, Options]
                public partial class BadOptions
                {
                    public int[,] Grid = new int[1, 1];
                }
            }
            """;

        GeneratorRunResult result = RunPersistenceGenerator(
            userCode,
            out Compilation outputCompilation,
            out var diagnostics
        );

        Assert.Equal(
            new[]
            {
                "ACASER001: Field 'Grid' on 'MyGame.BadOptions' uses 'int[*,*]', which an options type cannot store: "
                    + "only one-dimensional arrays are supported",
            },
            diagnostics
                .Concat(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken))
                .Where(d => d.Severity == DiagnosticSeverity.Error)
                .Select(d => d.Id + ": " + d.GetMessage(System.Globalization.CultureInfo.InvariantCulture))
        );
        Assert.Empty(result.GeneratedSources);
    }

    [Fact]
    public void PersistenceGenerator_RequiresSerializableNestedObjects()
    {
        const string userCode = """
            using Acacia.Engine.Persistence;

            namespace MyGame
            {
                public class Nested
                {
                    public int Value;
                }

                [System.Serializable, Options]
                public partial class BadOptions
                {
                    public Nested Nested = new Nested();
                }
            }
            """;

        GeneratorRunResult result = RunPersistenceGenerator(
            userCode,
            out Compilation outputCompilation,
            out var diagnostics
        );

        Assert.Contains(
            diagnostics.Concat(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken)),
            d => d.Id == "ACASER001" && d.GetMessage().Contains("must be [Serializable]", StringComparison.Ordinal)
        );
        Assert.Empty(result.GeneratedSources);
    }

    [Fact]
    public void PersistenceGenerator_ReportsInaccessibleOptionsTypes()
    {
        const string userCode = """
            using Acacia.Engine.Persistence;

            public static class Container
            {
                [Options]
                private sealed class HiddenOptions
                {
                    public int Value { get; set; }
                }
            }
            """;

        GeneratorRunResult result = RunPersistenceGenerator(
            userCode,
            out Compilation outputCompilation,
            out var diagnostics
        );

        Assert.Contains(
            diagnostics.Concat(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken)),
            d =>
                d.Id == "ACASER005"
                && d.GetMessage()
                    == "'Container.HiddenOptions' cannot be stored as an options type: generated code cannot name the "
                        + "type"
        );
        Assert.Empty(result.GeneratedSources);
    }

    [Fact]
    public void PersistenceGenerator_IgnoresForeignSameNameOptionsAttribute()
    {
        const string userCode = """
            namespace Foreign
            {
                public sealed class OptionsAttribute : System.Attribute { }
            }

            namespace MyGame
            {
                [Foreign.Options]
                public sealed class NotEngineOptions
                {
                    public int Value { get; set; }
                }
            }
            """;

        GeneratorRunResult result = RunPersistenceGenerator(
            userCode,
            out Compilation outputCompilation,
            out var diagnostics
        );

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );
        Assert.Empty(result.GeneratedSources);
    }

    [Fact]
    public void PersistenceGenerator_DoesNotTrustForeignSerializableOrListNames()
    {
        const string userCode = """
            using Acacia.Engine.Persistence;

            namespace Foreign
            {
                public sealed class SerializableAttribute : System.Attribute { }
                public sealed class List<T>
                {
                    public int Count => 0;
                    public T this[int index] => default!;
                    public void Add(T value) { }
                }
            }

            namespace MyGame
            {
                [Foreign.Serializable]
                public sealed class Nested
                {
                    public int Value;
                }

                [System.Serializable, Options]
                public sealed class EngineOptions
                {
                    public Nested Nested = new();
                }

                [System.Serializable, Options]
                public sealed class ListOptions
                {
                    public Foreign.List<int> Values = new();
                }
            }
            """;

        GeneratorRunResult result = RunPersistenceGenerator(
            userCode,
            out Compilation outputCompilation,
            out var diagnostics
        );

        ImmutableArray<Diagnostic> allDiagnostics = diagnostics
            .Concat(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken))
            .ToImmutableArray();
        Assert.Contains(allDiagnostics, d =>
            d.Id == "ACASER001" && d.GetMessage().Contains("Nested", StringComparison.Ordinal)
        );
        Assert.Contains(allDiagnostics, d =>
            d.Id == "ACASER001" && d.GetMessage().Contains("Values", StringComparison.Ordinal)
        );
        Assert.Empty(result.GeneratedSources);
    }

    [Fact]
    public void PersistenceGenerator_IgnoresForeignSameIdentitySaveSystem()
    {
        MetadataReference foreignPersistence = CompileReference(
                "Foreign.Persistence",
                """
                namespace Acacia.Engine.Persistence
                {
                    public static class SaveSystem
                    {
                        public static void Register<T>() where T : class { }
                    }
                }
                """
            )
            .WithProperties(new MetadataReferenceProperties(aliases: ImmutableArray.Create("foreign")));
        const string userCode = """
            extern alias foreign;

            public sealed class SaveData
            {
                public int Value { get; set; }
            }

            public static class Boot
            {
                public static void Register()
                {
                    foreign::Acacia.Engine.Persistence.SaveSystem.Register<SaveData>();
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            userCode,
            cancellationToken: TestContext.Current.CancellationToken
        );
        MetadataReference[] references = PlatformReferences().Append(foreignPersistence).ToArray();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "PersistenceForeignIdentityTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );
        GeneratorDriver driver = CSharpGeneratorDriver.Create(new PersistenceGenerator());
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation outputCompilation,
            out var diagnostics,
            TestContext.Current.CancellationToken
        );

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );
        Assert.Empty(Assert.Single(driver.GetRunResult().Results).GeneratedSources);
    }

    [Fact]
    public void PersistenceGenerator_DoesNotTreatForeignSameIdentityInterfaceAsSystemEnumerable()
    {
        const string userCode = """
            using Acacia.Engine.Persistence;

            namespace System.Collections
            {
                public interface IEnumerable { }
            }

            namespace MyGame
            {
                [System.Serializable]
                public sealed class ForeignEnumerable : System.Collections.IEnumerable
                {
                    public int Value;
                }

                [System.Serializable, Options]
                public sealed class EngineOptions
                {
                    public ForeignEnumerable Value = new();
                }
            }
            """;

        GeneratorRunResult result = RunPersistenceGenerator(
            userCode,
            out Compilation outputCompilation,
            out var diagnostics
        );

        Assert.DoesNotContain(
            diagnostics.Concat(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken)),
            d => d.Id is "ACASER001" or "ACASER005"
        );
        Assert.Single(result.GeneratedSources);
    }

    [Fact]
    public void PostcardReader_EnforcesPerWidthVarintCaps()
    {
        InvalidOperationException u16 = Assert.Throws<InvalidOperationException>(ReadUnterminatedU16);
        InvalidOperationException u32 = Assert.Throws<InvalidOperationException>(ReadUnterminatedU32);
        InvalidOperationException u64 = Assert.Throws<InvalidOperationException>(ReadUnterminatedU64);

        Assert.Contains("3-byte limit", u16.Message);
        Assert.Contains("5-byte limit", u32.Message);
        Assert.Contains("10-byte limit", u64.Message);

        static void ReadUnterminatedU16()
        {
            PostcardReader reader = new PostcardReader(new byte[] { 0x80, 0x80, 0x80, 0x00 });
            reader.ReadU16();
        }

        static void ReadUnterminatedU32()
        {
            PostcardReader reader = new PostcardReader(new byte[] { 0x80, 0x80, 0x80, 0x80, 0x80, 0x00 });
            reader.ReadU32();
        }

        static void ReadUnterminatedU64()
        {
            PostcardReader reader = new PostcardReader(
                new byte[] { 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x00 }
            );
            reader.ReadU64();
        }
    }

    [Fact]
    public void PostcardReader_RejectsTerminalVarintOverflow()
    {
        Assert.Throws<InvalidOperationException>(ReadOverflowingU16);
        Assert.Throws<InvalidOperationException>(ReadOverflowingU32);
        Assert.Throws<InvalidOperationException>(ReadOverflowingU64);

        static void ReadOverflowingU16()
        {
            PostcardReader reader = new PostcardReader(new byte[] { 0x80, 0x80, 0x04 });
            reader.ReadU16();
        }

        static void ReadOverflowingU32()
        {
            PostcardReader reader = new PostcardReader(new byte[] { 0x80, 0x80, 0x80, 0x80, 0x10 });
            reader.ReadU32();
        }

        static void ReadOverflowingU64()
        {
            PostcardReader reader = new PostcardReader(
                new byte[] { 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x02 }
            );
            reader.ReadU64();
        }
    }

    [Fact]
    public void BehaviourGenerator_EmitsRecursiveAggregateStorageAndLayouts()
    {
        const string userCode = """
            using System;
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace AggregateGame
            {
                [Serializable]
                public sealed class ChildSettings
                {
                    public int Lives = 3;
                }

                [Serializable]
                public struct NestedSettings
                {
                    public float Speed;
                    public string Note;
                }

                [Serializable]
                public sealed class Settings
                {
                    public int Health = 7;
                    public string Label = "declared";
                    public NestedSettings Nested;
                    public ChildSettings Child;
                    public List<int> Levels = new() { 2, 4 };
                    [SerializeField] private string _secret = "private";
                }

                [Serializable]
                public struct Pair
                {
                    public int X;
                    public string Label;
                }

                [Serializable]
                public struct Box<T>
                {
                    public T Value;
                }

                [Serializable]
                public struct ConstructorDefaults
                {
                    public int Value = 99;
                    public ConstructorDefaults() { }
                }

                public partial class AggregateScript : AcaciaScript
                {
                    public Settings Stats = new()
                    {
                        Health = 9,
                        Nested = new NestedSettings { Speed = 2.5f, Note = "nested" },
                    };
                    public Settings? OptionalStats;
                    public Box<int> Count = new() { Value = 4 };
                    public ConstructorDefaults ZeroStruct;
                    public Pair[] Points = new[] { new Pair { X = 1, Label = "a" } };
                    public List<Pair> Trail = new() { new Pair { X = 2, Label = "b" } };
                    public Dictionary<Pair, Pair> Lookup = new()
                    {
                        [new Pair { X = 3, Label = "key" }] = new Pair { X = 4, Label = "value" },
                    };
                    public HashSet<Pair> Unique = new() { new Pair { X = 5, Label = "set" } };
                }
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out Compilation outputCompilation,
            out ImmutableArray<Diagnostic> diagnostics
        );

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error
        );

        string manifestSource = Assert
            .Single(result.GeneratedSources, source => source.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument document = JsonDocument.Parse(ExtractGeneratedConstString(manifestSource, "Json"));
        JsonElement root = document.RootElement;
        JsonElement type = Assert.Single(root.GetProperty("types").EnumerateArray());

        Dictionary<string, JsonElement> fixedFields = type.GetProperty("fixedFields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);
        Assert.Equal(new[] { "Stats", "Health" }, JsonStrings(fixedFields["Stats.Health"], "memberPath"));
        Assert.Equal(9, fixedFields["Stats.Health"].GetProperty("defaultValue").GetInt32());
        Assert.Equal(3, fixedFields["Stats.Child.Lives"].GetProperty("defaultValue").GetInt32());
        Assert.Equal(4, fixedFields["Count.Value"].GetProperty("defaultValue").GetInt32());
        Assert.Equal(0, fixedFields["ZeroStruct.Value"].GetProperty("defaultValue").GetInt32());

        Dictionary<string, JsonElement> dynamicFields = type.GetProperty("dynamicFields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);
        Assert.Equal("declared", dynamicFields["Stats.Label"].GetProperty("defaultValue").GetString());
        Assert.Equal("private", dynamicFields["Stats._secret"].GetProperty("defaultValue").GetString());
        Assert.Equal("declared", dynamicFields["OptionalStats.Label"].GetProperty("defaultValue").GetString());
        Assert.Equal(new[] { "Stats", "Levels" }, JsonStrings(dynamicFields["Stats.Levels"], "memberPath"));

        AssertAggregateRole(dynamicFields["Points"], "elementLayout", expectedTag: 19);
        AssertAggregateRole(dynamicFields["Trail"], "elementLayout", expectedTag: 19);
        AssertAggregateRole(dynamicFields["Unique"], "elementLayout", expectedTag: 19);
        AssertAggregateRole(dynamicFields["Lookup"], "keyLayout", expectedTag: 19);
        AssertAggregateRole(dynamicFields["Lookup"], "valueLayout", expectedTag: 19);
        Assert.Empty(dynamicFields["Lookup"].GetProperty("elementLayout").EnumerateArray());
        Assert.Equal(1, dynamicFields["Points"].GetProperty("defaultValue")[0].GetProperty("X").GetInt32());
        Assert.Equal(
            "value",
            dynamicFields["Lookup"].GetProperty("defaultValue")[0][1].GetProperty("Label").GetString()
        );

        Dictionary<string, JsonElement> aggregateFields = type.GetProperty("aggregateFields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);
        Assert.False(aggregateFields["Stats"].GetProperty("isValueType").GetBoolean());
        Assert.True(aggregateFields["Stats.Nested"].GetProperty("isValueType").GetBoolean());
        Assert.False(aggregateFields["Stats.Child"].GetProperty("isValueType").GetBoolean());
        Assert.True(aggregateFields["Count"].GetProperty("isValueType").GetBoolean());
        Assert.Equal("AggregateGame.Box<System.Int32>", aggregateFields["Count"].GetProperty("typeName").GetString());
        Assert.Equal(new[] { "OptionalStats" }, JsonStrings(aggregateFields["OptionalStats"], "memberPath"));
        Assert.Equal(
            new[] { "OptionalStats", "Nested" },
            JsonStrings(aggregateFields["OptionalStats.Nested"], "memberPath")
        );
        Assert.Equal(
            "AggregateGame.ChildSettings",
            aggregateFields["OptionalStats.Child"].GetProperty("typeName").GetString()
        );

        string serializer = Assert
            .Single(result.GeneratedSources, source => source.HintName == "ScriptSerializer.g.cs")
            .SourceText.ToString();
        Assert.DoesNotContain("WriteField(writer, \"Stats\"", serializer, StringComparison.Ordinal);
        Assert.DoesNotContain("WriteField(writer, \"Count\"", serializer, StringComparison.Ordinal);
    }

    [Fact]
    public void BehaviourGenerator_ReportsDeterministicAggregateShapeDiagnostics()
    {
        string depthTypes = string.Join(
            System.Environment.NewLine,
            Enumerable
                .Range(0, 17)
                .Select(index =>
                    index == 16
                        ? $"[Serializable] public sealed class Depth{index} {{ public int Value; }}"
                        : $"[Serializable] public sealed class Depth{index} {{ public Depth{index + 1} Next = new(); }}"
                )
        );
        string userCode = $$"""
            using System;
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace InvalidAggregates
            {
                [Serializable] public sealed class CycleA { public CycleB Next = new(); }
                [Serializable] public sealed class CycleB { public CycleA Next = new(); }
                [Serializable] public sealed class NoDefault { public NoDefault(int value) { } public int Value; }
                [Serializable]
                public sealed class ConstructorWrites { public ConstructorWrites() { Value = 8; } public int Value; }
                [Serializable] public sealed class ClassElement { public int Value; }
                [Serializable] public struct NestedCollection { public List<int> Values; }
                {{depthTypes}}

                public partial class InvalidScript : AcaciaScript
                {
                    public CycleA Cycle = new();
                    public NoDefault MissingConstructor = null!;
                    public ConstructorWrites ExecutableConstructor = new();
                    public List<ClassElement> ClassElements = new();
                    public NestedCollection[] NestedCollections = Array.Empty<NestedCollection>();
                    public Depth0 TooDeep = new();
                }
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic[] aggregateDiagnostics = diagnostics
            .Where(diagnostic => diagnostic.Id == "ACACIA009")
            .OrderBy(diagnostic => diagnostic.GetMessage(), StringComparer.Ordinal)
            .ToArray();
        Assert.Equal(6, aggregateDiagnostics.Length);
        string messages = string.Join("\n", aggregateDiagnostics.Select(diagnostic => diagnostic.GetMessage()));
        Assert.Contains("Cycle.Next.Next", messages, StringComparison.Ordinal);
        Assert.Contains("without a parameterless constructor", messages, StringComparison.Ordinal);
        Assert.Contains("parameterless constructor contains executable code", messages, StringComparison.Ordinal);
        Assert.Contains("ClassElements.element", messages, StringComparison.Ordinal);
        Assert.Contains("NestedCollections.element.Values", messages, StringComparison.Ordinal);
        Assert.Contains("exceeds the maximum nesting depth of 16", messages, StringComparison.Ordinal);
        Assert.DoesNotContain(result.Diagnostics, diagnostic => diagnostic.Id == "ACASER001");
    }

    [Fact]
    public void BehaviourGenerator_ValidatesAggregateFieldsInheritedFromAbstractScriptBases()
    {
        const string userCode = """
            using System;
            using Acacia.Engine;

            namespace InheritedAggregateValidation
            {
                [Serializable]
                public sealed class BadAggregate
                {
                    public DateTime Unsupported;
                }

                public abstract partial class BaseScript : AcaciaScript
                {
                    public BadAggregate Data = new();
                }

                public partial class DerivedScript : BaseScript { }
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic aggregateDiagnostic = Assert.Single(diagnostics.Where(diagnostic => diagnostic.Id == "ACACIA009"));
        Assert.Contains("Data.Unsupported", aggregateDiagnostic.GetMessage(), StringComparison.Ordinal);
        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Id == "ACASER001");

        string serializer = Assert
            .Single(result.GeneratedSources, source => source.HintName == "ScriptSerializer.g.cs")
            .SourceText.ToString();
        Assert.DoesNotContain("WriteField(writer, \"Data\"", serializer, StringComparison.Ordinal);
    }
}
