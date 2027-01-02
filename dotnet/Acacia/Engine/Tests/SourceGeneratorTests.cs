using System.Collections.Immutable;
using System.Text;
using System.Text.Json;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void XxHash64_EmptyInput_MatchesReferenceVector()
    {
        ulong hash = XxHash64.Hash(Array.Empty<byte>());
        Assert.Equal(0xEF46DB3751D8E999UL, hash);
    }

    [Fact]
    public void XxHash64_SingleByte_MatchesReferenceVector()
    {
        ulong hash = XxHash64.Hash(new byte[] { (byte)'a' });
        Assert.Equal(0xD24EC4F1A98C6E5BUL, hash);
    }

    [Fact]
    public void XxHash64_IsDeterministic()
    {
        byte[] input = Encoding.UTF8.GetBytes("TestScript");
        ulong hash1 = XxHash64.Hash(input);
        ulong hash2 = XxHash64.Hash(input);
        Assert.Equal(hash1, hash2);
    }

    [Fact]
    public void EcsFieldManifest_Includes_Fieldless_Behaviors_For_Strict_Pairing()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace Game;

            public class Marker : AcaciaScript
            {
            }
            """;

        CSharpCompilation compilation = CSharpCompilation.Create(
            "FieldlessManifestTest",
            new[] { CSharpSyntaxTree.ParseText(userCode, cancellationToken: TestContext.Current.CancellationToken) },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true)
        );
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() }
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation outputCompilation,
            out ImmutableArray<Diagnostic> diagnostics,
            TestContext.Current.CancellationToken
        );

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error
        );

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        string source = Assert
            .Single(result.GeneratedSources, generated => generated.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument manifest = JsonDocument.Parse(ExtractGeneratedConstString(source, "Json"));
        Assert.Empty(manifest.RootElement.GetProperty("referenceTypes").EnumerateArray());
        JsonElement type = Assert.Single(manifest.RootElement.GetProperty("types").EnumerateArray());
        Assert.Equal("Game.Marker", type.GetProperty("fullName").GetString());
        Assert.False(type.TryGetProperty("typeAliases", out _));
        Assert.Equal(0, type.GetProperty("fixedFields").GetArrayLength());
        Assert.Equal(0, type.GetProperty("dynamicFields").GetArrayLength());
        Assert.Equal(0, type.GetProperty("aggregateFields").GetArrayLength());

        string serializer = Assert
            .Single(result.GeneratedSources, generated => generated.HintName == "ScriptSerializer.g.cs")
            .SourceText.ToString();
        Assert.Contains("ScriptSerializer.RegisterGeneratedModule(", serializer, StringComparison.Ordinal);
        Assert.Contains(
            "TreeSerializer.WriteTable((global::Game.Marker)instance)",
            serializer,
            StringComparison.Ordinal
        );
        Assert.Contains("\"FieldlessManifestTest\"", serializer, StringComparison.Ordinal);
        Assert.Contains("\"Game.Marker\"", serializer, StringComparison.Ordinal);
        Assert.Contains("runtimeType == typeof(global::Game.Marker)", serializer, StringComparison.Ordinal);
        Assert.DoesNotContain("GeneratedSerialize", serializer, StringComparison.Ordinal);
        Assert.DoesNotContain("GeneratedDeserialize", serializer, StringComparison.Ordinal);
        Assert.DoesNotContain("GeneratedTypeName", serializer, StringComparison.Ordinal);
    }

    [Fact]
    public void EcsFieldManifest_OwnsExactReplicationPolicy()
    {
        const string userCode = """
            using System.Collections.Generic;
            using Acacia.Engine;
            using Acacia.Engine.Networking;

            namespace Game;

            public partial class PlayerState : AcaciaScript
            {
                [Replicated] public int Health;
                [Replicated(true)] public List<int> History = new();
                [Replicated(predict: true, interpolate: true)] public float Position;
                public int LocalOnly;
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out Compilation outputCompilation,
            out ImmutableArray<Diagnostic> diagnostics
        );

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Id == "ACACIA015");
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error
        );
        string source = Assert
            .Single(result.GeneratedSources, generated => generated.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument manifest = JsonDocument.Parse(ExtractGeneratedConstString(source, "Json"));
        JsonElement type = Assert.Single(manifest.RootElement.GetProperty("types").EnumerateArray());
        Dictionary<string, JsonElement> fixedFields = type.GetProperty("fixedFields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);
        Assert.True(fixedFields["Health"].GetProperty("replicated").GetBoolean());
        Assert.False(fixedFields["Health"].GetProperty("predict").GetBoolean());
        Assert.False(fixedFields["LocalOnly"].GetProperty("replicated").GetBoolean());
        Assert.False(fixedFields["LocalOnly"].GetProperty("predict").GetBoolean());
        JsonElement history = Assert.Single(type.GetProperty("dynamicFields").EnumerateArray());
        Assert.Equal("History", history.GetProperty("name").GetString());
        Assert.True(history.GetProperty("replicated").GetBoolean());
        Assert.True(history.GetProperty("predict").GetBoolean());
        Assert.False(history.GetProperty("interpolate").GetBoolean());
        Assert.True(fixedFields["Position"].GetProperty("predict").GetBoolean());
        Assert.True(fixedFields["Position"].GetProperty("interpolate").GetBoolean());
        Assert.False(fixedFields["Health"].GetProperty("interpolate").GetBoolean());
    }

    [Fact]
    public void EcsFieldManifest_DerivedFieldHidesBaseReplicationPolicy()
    {
        const string userCode = """
            using Acacia.Engine;
            using Acacia.Engine.Networking;

            namespace Game;

            public abstract class BaseState : AcaciaScript
            {
                [Replicated] public int Value;
            }

            public partial class DerivedState : BaseState
            {
                public new float Value;
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out Compilation outputCompilation,
            out ImmutableArray<Diagnostic> diagnostics
        );

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Id == "ACACIA015");
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error
        );
        string source = Assert
            .Single(result.GeneratedSources, generated => generated.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument manifest = JsonDocument.Parse(ExtractGeneratedConstString(source, "Json"));
        JsonElement type = Assert.Single(manifest.RootElement.GetProperty("types").EnumerateArray());
        JsonElement field = Assert.Single(type.GetProperty("fixedFields").EnumerateArray());
        Assert.Equal("Value", field.GetProperty("name").GetString());
        Assert.Equal("f32", field.GetProperty("rustType").GetString());
        Assert.False(field.GetProperty("replicated").GetBoolean());
        Assert.False(field.GetProperty("predict").GetBoolean());
    }

    [Fact]
    public void BehaviourRegistrationGenerator_RejectsReplicationOutsideNativeEcsStorage()
    {
        const string userCode = """
            using System;
            using Acacia.Engine;
            using Acacia.Engine.Networking;

            namespace Game;

            public partial class InvalidReplication : AcaciaScript
            {
                [Replicated] private int Hidden;
                [NonSerialized, Replicated] public int Excluded;
                [Replicated] public object Unsupported = new();
                [Replicated] public static int Shared;
                [Replicated(interpolate: true)] public int Discrete;
                [Replicated(interpolate: true)] public float[] Samples = [];
            }
            """;

        RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);
        Diagnostic[] replicationErrors = diagnostics.Where(diagnostic => diagnostic.Id == "ACACIA015").ToArray();
        Assert.Equal(6, replicationErrors.Length);
        Assert.Contains(replicationErrors, diagnostic => diagnostic.GetMessage().Contains("Hidden"));
        Assert.Contains(replicationErrors, diagnostic => diagnostic.GetMessage().Contains("Excluded"));
        Assert.Contains(replicationErrors, diagnostic => diagnostic.GetMessage().Contains("Unsupported"));
        Assert.Contains(replicationErrors, diagnostic => diagnostic.GetMessage().Contains("Shared"));
        Assert.Contains(replicationErrors, diagnostic => diagnostic.GetMessage().Contains("Discrete"));
        Assert.Contains(replicationErrors, diagnostic => diagnostic.GetMessage().Contains("Samples"));
    }

    [Fact]
    public void ScriptSerializer_Uses_Exact_Runtime_Type_For_Concrete_Base_And_Derived_Scripts()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace SerializerInheritance;

            public class ConcreteBase : AcaciaScript { }
            public sealed class ConcreteDerived : ConcreteBase { }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out Compilation outputCompilation,
            out var diagnostics
        );
        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error
        );

        string serializer = Assert
            .Single(result.GeneratedSources, generated => generated.HintName == "ScriptSerializer.g.cs")
            .SourceText.ToString();
        Assert.Contains(
            "runtimeType == typeof(global::SerializerInheritance.ConcreteBase)",
            serializer,
            StringComparison.Ordinal
        );
        Assert.Contains(
            "runtimeType == typeof(global::SerializerInheritance.ConcreteDerived)",
            serializer,
            StringComparison.Ordinal
        );
        Assert.DoesNotContain("case global::SerializerInheritance.ConcreteBase", serializer, StringComparison.Ordinal);
        Assert.DoesNotContain(
            "case global::SerializerInheritance.ConcreteDerived",
            serializer,
            StringComparison.Ordinal
        );
    }

    [Fact]
    public void ReferenceAttribute_IsFieldOnlyAndNonRepeatable()
    {
        AttributeUsageAttribute usage = Assert.IsType<AttributeUsageAttribute>(
            Attribute.GetCustomAttribute(typeof(ReferenceAttribute), typeof(AttributeUsageAttribute))
        );

        Assert.Equal(AttributeTargets.Field, usage.ValidOn);
        Assert.False(usage.AllowMultiple);
        Assert.False(usage.Inherited);
    }

    [Fact]
    public void BehaviourGenerator_EmitsExactReflectionFreeReferenceFactoryRegistration()
    {
        const string userCode = """
            using System;
            using Acacia.Engine;

            namespace FactoryGame;

            public static class Container
            {
                [Serializable]
                public sealed class Payload
                {
                }
            }

            [Serializable]
            internal sealed class UnrelatedAggregate
            {
            }

            public partial class FactoryScript : AcaciaScript
            {
                [Reference] public Container.Payload? Value;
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

        const string canonicalName = "FactoryGame.Container.Payload";
        ulong typeId = XxHash64.Hash(Encoding.UTF8.GetBytes(canonicalName));
        string source = Assert
            .Single(result.GeneratedSources, generated => generated.HintName == "ReferenceFactoryRegistration.g.cs")
            .SourceText.ToString();
        string expected =
            $$"""
                // <auto-generated/>
                #nullable enable
                using Acacia.Engine.CompilerServices;

                namespace Acacia.Engine
                {
                    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
                    internal static class GeneratedReferenceFactoryRegistration
                    {
                        private static ulong Type_{{typeId:X16}} => 0UL;

                        internal static void RegisterAll()
                        {
                            {{
                                "ScriptReferenceRuntime.RegisterFactory<global::FactoryGame.Container.Payload>("
                                + $"0x{typeId:X16}UL, Type_{typeId:X16}, \"FactoryGame.Container.Payload\", "
                                + "static () => new global::FactoryGame.Container.Payload());"
                            }}
                        }
                    }
                }
                """
            + System.Environment.NewLine;
        Assert.Equal(expected.ReplaceLineEndings(), source.ReplaceLineEndings());
        Assert.DoesNotContain("UnrelatedAggregate", source, StringComparison.Ordinal);
    }

    [Fact]
    public void BehaviourGenerator_EmitsReferenceGraphAndRidRoles()
    {
        const string userCode = """
            using System;
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace ReferenceGame;

            public interface IAbility { }
            public interface IModifier { }

            [Serializable]
            public sealed class Buff : IModifier
            {
                public int Amount = 3;
            }

            [Serializable]
            public sealed class Fire : IAbility
            {
                public float Damage = 4;
            }

            [Serializable]
            public sealed class Ice : IAbility
            {
                public int Slow = 2;
                [Reference] public IModifier? Modifier;
            }

            [Serializable]
            public struct Holder
            {
                [Reference] public IAbility? Nested;
                public int Count;
            }

            public partial class ReferenceScript : AcaciaScript
            {
                [Reference] public IAbility? Current;
                [Reference] public IAbility[]? Array;
                [Reference] public List<IAbility>? List;
                [Reference] public HashSet<IAbility>? Set;
                [Reference] public Dictionary<string, IAbility>? Map;
                public Holder Data;
                public Holder[]? Holders;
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

        string source = Assert
            .Single(result.GeneratedSources, generated => generated.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument manifest = JsonDocument.Parse(ExtractGeneratedConstString(source, "Json"));
        JsonElement root = manifest.RootElement;

        JsonElement[] referenceTypes = root.GetProperty("referenceTypes").EnumerateArray().ToArray();
        Assert.Equal(
            new[] { "ReferenceGame.Buff", "ReferenceGame.Fire", "ReferenceGame.Ice" },
            referenceTypes.Select(type => type.GetProperty("fullName").GetString()).ToArray()
        );
        Assert.All(referenceTypes, type => Assert.True(type.GetProperty("factoryEligible").GetBoolean()));
        JsonElement ice = referenceTypes.Single(type =>
            type.GetProperty("fullName").GetString() == "ReferenceGame.Ice"
        );
        Assert.False(ice.TryGetProperty("typeAliases", out _));
        JsonElement iceModifier = ice.GetProperty("fixedFields")
            .EnumerateArray()
            .Single(field => field.GetProperty("name").GetString() == "Modifier");
        Assert.Equal(20, iceModifier.GetProperty("typeTag").GetInt32());
        Assert.Equal(
            "ReferenceGame.IModifier",
            iceModifier.GetProperty("referenceContract").GetProperty("declaredType").GetString()
        );
        Assert.Equal(
            "ReferenceGame.Buff",
            Assert
                .Single(iceModifier.GetProperty("referenceContract").GetProperty("implementers").EnumerateArray())
                .GetProperty("fullName")
                .GetString()
        );
        JsonElement iceSlow = ice.GetProperty("fixedFields")
            .EnumerateArray()
            .Single(field => field.GetProperty("name").GetString() == "Slow");
        Assert.Equal(JsonValueKind.Null, iceSlow.GetProperty("referenceContract").ValueKind);

        JsonElement script = Assert.Single(root.GetProperty("types").EnumerateArray());
        Dictionary<string, JsonElement> fixedFields = script
            .GetProperty("fixedFields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);
        Assert.Equal(20, fixedFields["Current"].GetProperty("typeTag").GetInt32());
        Assert.Equal("u64", fixedFields["Current"].GetProperty("rustType").GetString());
        Assert.Equal(8, fixedFields["Current"].GetProperty("size").GetInt32());
        Assert.Equal(JsonValueKind.Null, fixedFields["Current"].GetProperty("defaultValue").ValueKind);
        Assert.Equal(20, fixedFields["Data.Nested"].GetProperty("typeTag").GetInt32());
        Assert.Equal(new[] { "Data", "Nested" }, JsonStrings(fixedFields["Data.Nested"], "memberPath"));
        Assert.All(new[] { "Array", "List", "Set", "Map" }, name =>
            Assert.False(fixedFields.ContainsKey(name), $"{name} must not also receive a fixed RID slot")
        );

        Dictionary<string, JsonElement> dynamicFields = script
            .GetProperty("dynamicFields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);
        Assert.Equal(20, dynamicFields["Array"].GetProperty("elementTag").GetInt32());
        Assert.Equal(20, dynamicFields["List"].GetProperty("elementTag").GetInt32());
        Assert.Equal(20, dynamicFields["Set"].GetProperty("elementTag").GetInt32());
        Assert.Equal(20, dynamicFields["Map"].GetProperty("valueTag").GetInt32());
        Assert.All(new[] { "Array", "List", "Set", "Map" }, name =>
            Assert.Equal(
                "ReferenceGame.IAbility",
                dynamicFields[name].GetProperty("referenceContract").GetProperty("declaredType").GetString()
            )
        );

        JsonElement holders = dynamicFields["Holders"];
        Assert.Equal(19, holders.GetProperty("elementTag").GetInt32());
        Assert.Equal(JsonValueKind.Null, holders.GetProperty("referenceContract").ValueKind);
        JsonElement nestedLeaf = holders
            .GetProperty("elementLayout")
            .EnumerateArray()
            .Single(leaf => leaf.GetProperty("path").GetString() == "Nested");
        Assert.Equal(20, nestedLeaf.GetProperty("tag").GetInt32());
        Assert.Equal(
            "ReferenceGame.IAbility",
            nestedLeaf.GetProperty("referenceContract").GetProperty("declaredType").GetString()
        );
        JsonElement countLeaf = holders
            .GetProperty("elementLayout")
            .EnumerateArray()
            .Single(leaf => leaf.GetProperty("path").GetString() == "Count");
        Assert.Equal(JsonValueKind.Null, countLeaf.GetProperty("referenceContract").ValueKind);

        string[] abilityImplementers = fixedFields["Current"]
            .GetProperty("referenceContract")
            .GetProperty("implementers")
            .EnumerateArray()
            .Select(implementer => implementer.GetProperty("fullName").GetString()!)
            .ToArray();
        Assert.Equal(new[] { "ReferenceGame.Fire", "ReferenceGame.Ice" }, abilityImplementers);

        string descriptorSource = Assert
            .Single(result.GeneratedSources, generated => generated.HintName == "GeneratedDescriptorManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument descriptor = JsonDocument.Parse(
            ExtractGeneratedPropertyString(descriptorSource, "DescriptorManifestJson")
        );
        Dictionary<string, JsonElement> descriptorFields = Assert
            .Single(descriptor.RootElement.GetProperty("components").EnumerateArray())
            .GetProperty("fields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);
        string abilityDescriptor = ReferenceDescriptorJson(
            "ReferenceGame.IAbility",
            "ReferenceGame.Fire",
            "ReferenceGame.Ice"
        );
        Assert.Equal(abilityDescriptor, descriptorFields["Current"].GetProperty("ty").GetRawText());
        Assert.Equal(
            abilityDescriptor,
            descriptorFields["Array"].GetProperty("ty").GetProperty("element").GetRawText()
        );
        Assert.Equal(
            abilityDescriptor,
            descriptorFields["Map"]
                .GetProperty("ty")
                .GetProperty("element")
                .GetProperty("fields")[1]
                .GetProperty("ty")
                .GetRawText()
        );
        Assert.Equal(
            abilityDescriptor,
            descriptorFields["Data"].GetProperty("ty").GetProperty("fields")[0].GetProperty("ty").GetRawText()
        );
        Assert.Equal(
            abilityDescriptor,
            descriptorFields["Holders"]
                .GetProperty("ty")
                .GetProperty("element")
                .GetProperty("fields")[0]
                .GetProperty("ty")
                .GetRawText()
        );
    }

    [Fact]
    public void BehaviourGenerator_ReportsReferenceShapeAndInitializerDiagnostics()
    {
        const string userCode = """
            using System;
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace ReferenceErrors;

            public interface IThing { }
            [Serializable] public struct ValueThing : IThing { public int Value; }
            [Serializable] public sealed class GenericThing<T> : IThing { }
            public sealed class MissingSerializable : IThing { }
            [Serializable] public sealed class MissingFactory : IThing
            {
                private MissingFactory() { }
            }

            public partial class Broken : AcaciaScript
            {
                [Reference] public IThing? Value = new MissingSerializable();
                [Reference] public List<IThing>? Values = new();
                [Reference] public Dictionary<IThing, IThing>? InvalidKeys;
                [Reference] public int InvalidPrimitive;
                [Reference] public IThing? ValidNull = null;
                [Reference] public IThing? ValidDefault = default;
            }
            """;

        RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic[] referenceDiagnostics = diagnostics
            .Where(diagnostic => diagnostic.Id is "ACACIA012" or "ACACIA013" or "ACACIA014")
            .ToArray();
        Assert.Contains(referenceDiagnostics, diagnostic =>
            diagnostic.Id == "ACACIA012" && diagnostic.GetMessage().Contains("ValueThing", StringComparison.Ordinal)
        );
        Assert.Contains(referenceDiagnostics, diagnostic =>
            diagnostic.Id == "ACACIA013" && diagnostic.GetMessage().Contains("GenericThing", StringComparison.Ordinal)
        );
        Assert.Contains(referenceDiagnostics, diagnostic =>
            diagnostic.Id == "ACACIA013"
            && diagnostic.GetMessage().Contains("MissingSerializable", StringComparison.Ordinal)
        );
        Assert.Contains(referenceDiagnostics, diagnostic =>
            diagnostic.Id == "ACACIA013" && diagnostic.GetMessage().Contains("MissingFactory", StringComparison.Ordinal)
        );
        Assert.Contains(referenceDiagnostics, diagnostic =>
            diagnostic.Id == "ACACIA013"
            && diagnostic.GetMessage().Contains("Dictionary reference keys", StringComparison.Ordinal)
        );
        Assert.Contains(referenceDiagnostics, diagnostic =>
            diagnostic.Id == "ACACIA012" && diagnostic.GetMessage().Contains("System.Int32", StringComparison.Ordinal)
        );
        Assert.Equal(2, referenceDiagnostics.Count(diagnostic => diagnostic.Id == "ACACIA014"));
        Assert.DoesNotContain(diagnostics, diagnostic =>
            diagnostic.Id == "ACACIA014"
            && (
                diagnostic.GetMessage().Contains("ValidNull", StringComparison.Ordinal)
                || diagnostic.GetMessage().Contains("ValidDefault", StringComparison.Ordinal)
            )
        );
    }
}
