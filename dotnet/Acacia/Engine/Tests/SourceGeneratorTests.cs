using System.Collections.Immutable;
using System.Text;
using System.Text.Json;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Diagnostics;
using Microsoft.CodeAnalysis.Text;
using Xunit;

namespace Acacia.Engine.Tests;

public class SourceGeneratorTests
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
            new[] { CSharpSyntaxTree.ParseText(userCode) },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true));
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation outputCompilation,
            out ImmutableArray<Diagnostic> diagnostics);

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(
            outputCompilation.GetDiagnostics(),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        string source = Assert.Single(
                result.GeneratedSources,
                generated => generated.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument manifest = JsonDocument.Parse(ExtractGeneratedConstString(source, "Json"));
        Assert.Equal(6, manifest.RootElement.GetProperty("schemaVersion").GetInt32());
        Assert.Empty(manifest.RootElement.GetProperty("referenceTypes").EnumerateArray());
        JsonElement type = Assert.Single(manifest.RootElement.GetProperty("types").EnumerateArray());
        Assert.Equal("Game.Marker", type.GetProperty("fullName").GetString());
        Assert.Equal(0, type.GetProperty("typeAliases").GetArrayLength());
        Assert.Equal(0, type.GetProperty("fixedFields").GetArrayLength());
        Assert.Equal(0, type.GetProperty("dynamicFields").GetArrayLength());
        Assert.Equal(0, type.GetProperty("aggregateFields").GetArrayLength());

        string serializer = Assert.Single(
                result.GeneratedSources,
                generated => generated.HintName == "ScriptSerializer.g.cs")
            .SourceText.ToString();
        Assert.Contains("ScriptSerializer.RegisterGeneratedModule(", serializer, StringComparison.Ordinal);
        Assert.Contains("SerializePayload", serializer, StringComparison.Ordinal);
        Assert.Contains("\"FieldlessManifestTest\"", serializer, StringComparison.Ordinal);
        Assert.Contains("\"Game.Marker\"", serializer, StringComparison.Ordinal);
        Assert.Contains(
            "runtimeType == typeof(global::Game.Marker)",
            serializer,
            StringComparison.Ordinal);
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

            namespace Game;

            public partial class PlayerState : AcaciaScript
            {
                [Replicated] public int Health;
                [Replicated(true)] public List<int> History = new();
                public int LocalOnly;
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out Compilation outputCompilation,
            out ImmutableArray<Diagnostic> diagnostics);

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Id == "ACACIA015");
        Assert.DoesNotContain(
            outputCompilation.GetDiagnostics(),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        string source = Assert.Single(
                result.GeneratedSources,
                generated => generated.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument manifest = JsonDocument.Parse(ExtractGeneratedConstString(source, "Json"));
        Assert.Equal(6, manifest.RootElement.GetProperty("schemaVersion").GetInt32());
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
    }

    [Fact]
    public void EcsFieldManifest_DerivedFieldHidesBaseReplicationPolicy()
    {
        const string userCode = """
            using Acacia.Engine;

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
            out ImmutableArray<Diagnostic> diagnostics);

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Id == "ACACIA015");
        Assert.DoesNotContain(
            outputCompilation.GetDiagnostics(),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        string source = Assert.Single(
                result.GeneratedSources,
                generated => generated.HintName == "GeneratedEcsFieldManifest.g.cs")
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

            namespace Game;

            public partial class InvalidReplication : AcaciaScript
            {
                [Replicated] private int Hidden;
                [NonSerialized, Replicated] public int Excluded;
                [Replicated] public object Unsupported = new();
                [Replicated] public static int Shared;
            }
            """;

        RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);
        Diagnostic[] replicationErrors = diagnostics
            .Where(diagnostic => diagnostic.Id == "ACACIA015")
            .ToArray();
        Assert.Equal(4, replicationErrors.Length);
        Assert.Contains(replicationErrors, diagnostic => diagnostic.GetMessage().Contains("Hidden"));
        Assert.Contains(replicationErrors, diagnostic => diagnostic.GetMessage().Contains("Excluded"));
        Assert.Contains(replicationErrors, diagnostic => diagnostic.GetMessage().Contains("Unsupported"));
        Assert.Contains(replicationErrors, diagnostic => diagnostic.GetMessage().Contains("Shared"));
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
            out var diagnostics);
        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(
            outputCompilation.GetDiagnostics(),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);

        string serializer = Assert.Single(
                result.GeneratedSources,
                generated => generated.HintName == "ScriptSerializer.g.cs")
            .SourceText.ToString();
        Assert.Contains(
            "runtimeType == typeof(global::SerializerInheritance.ConcreteBase)",
            serializer,
            StringComparison.Ordinal);
        Assert.Contains(
            "runtimeType == typeof(global::SerializerInheritance.ConcreteDerived)",
            serializer,
            StringComparison.Ordinal);
        Assert.DoesNotContain(
            "case global::SerializerInheritance.ConcreteBase",
            serializer,
            StringComparison.Ordinal);
        Assert.DoesNotContain(
            "case global::SerializerInheritance.ConcreteDerived",
            serializer,
            StringComparison.Ordinal);
    }

    [Fact]
    public void ReferenceAttribute_IsFieldOnlyAndNonRepeatable()
    {
        AttributeUsageAttribute usage = Assert.IsType<AttributeUsageAttribute>(
            Attribute.GetCustomAttribute(typeof(ReferenceAttribute), typeof(AttributeUsageAttribute)));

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
            out ImmutableArray<Diagnostic> diagnostics);

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(
            outputCompilation.GetDiagnostics(),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);

        const string canonicalName = "FactoryGame.Container.Payload";
        ulong typeId = XxHash64.Hash(Encoding.UTF8.GetBytes(canonicalName));
        string source = Assert.Single(
                result.GeneratedSources,
                generated => generated.HintName == "ReferenceFactoryRegistration.g.cs")
            .SourceText.ToString();
        string expected = $$"""
            // <auto-generated/>
            #nullable enable

            namespace Acacia.Engine
            {
                [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
                internal static class GeneratedReferenceFactoryRegistration
                {
                    private static ulong Type_{{typeId:X16}} => 0UL;

                    internal static void RegisterAll()
                    {
                        ScriptReferenceRuntime.RegisterFactory(0x{{typeId:X16}}UL, Type_{{typeId:X16}}, "FactoryGame.Container.Payload", static () => new global::FactoryGame.Container.Payload());
                    }
                }
            }
            """ + Environment.NewLine;
        Assert.Equal(expected.ReplaceLineEndings(), source.ReplaceLineEndings());
        Assert.DoesNotContain("UnrelatedAggregate", source, StringComparison.Ordinal);
    }

    [Fact]
    public void BehaviourGenerator_EmitsSchemaFiveReferenceGraphAndRidRoles()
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

            [Serializable, RenamedFrom("ReferenceGame.LegacyIce")]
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
            out ImmutableArray<Diagnostic> diagnostics);

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(
            outputCompilation.GetDiagnostics(),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);

        string source = Assert.Single(
                result.GeneratedSources,
                generated => generated.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument manifest = JsonDocument.Parse(ExtractGeneratedConstString(source, "Json"));
        JsonElement root = manifest.RootElement;
        Assert.Equal(6, root.GetProperty("schemaVersion").GetInt32());

        JsonElement[] referenceTypes = root.GetProperty("referenceTypes").EnumerateArray().ToArray();
        Assert.Equal(
            new[] { "ReferenceGame.Buff", "ReferenceGame.Fire", "ReferenceGame.Ice" },
            referenceTypes.Select(type => type.GetProperty("fullName").GetString()).ToArray());
        Assert.All(referenceTypes, type => Assert.True(type.GetProperty("factoryEligible").GetBoolean()));
        JsonElement ice = referenceTypes.Single(
            type => type.GetProperty("fullName").GetString() == "ReferenceGame.Ice");
        Assert.Equal(
            new[] { "ReferenceGame.LegacyIce" },
            JsonStrings(ice, "typeAliases"));
        JsonElement iceModifier = ice.GetProperty("fixedFields").EnumerateArray()
            .Single(field => field.GetProperty("name").GetString() == "Modifier");
        Assert.Equal(20, iceModifier.GetProperty("typeTag").GetInt32());
        Assert.Equal("ReferenceGame.IModifier", iceModifier
            .GetProperty("referenceContract").GetProperty("declaredType").GetString());
        Assert.Equal("ReferenceGame.Buff", Assert.Single(iceModifier
            .GetProperty("referenceContract").GetProperty("implementers").EnumerateArray())
            .GetProperty("fullName").GetString());
        JsonElement iceSlow = ice.GetProperty("fixedFields").EnumerateArray()
            .Single(field => field.GetProperty("name").GetString() == "Slow");
        Assert.Equal(JsonValueKind.Null, iceSlow.GetProperty("referenceContract").ValueKind);

        JsonElement script = Assert.Single(root.GetProperty("types").EnumerateArray());
        Dictionary<string, JsonElement> fixedFields = script.GetProperty("fixedFields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);
        Assert.Equal(20, fixedFields["Current"].GetProperty("typeTag").GetInt32());
        Assert.Equal("u64", fixedFields["Current"].GetProperty("rustType").GetString());
        Assert.Equal(8, fixedFields["Current"].GetProperty("size").GetInt32());
        Assert.Equal(JsonValueKind.Null, fixedFields["Current"].GetProperty("defaultValue").ValueKind);
        Assert.Equal(20, fixedFields["Data.Nested"].GetProperty("typeTag").GetInt32());
        Assert.Equal(new[] { "Data", "Nested" }, JsonStrings(fixedFields["Data.Nested"], "memberPath"));
        Assert.All(
            new[] { "Array", "List", "Set", "Map" },
            name => Assert.False(fixedFields.ContainsKey(name), $"{name} must not also receive a fixed RID slot"));

        Dictionary<string, JsonElement> dynamicFields = script.GetProperty("dynamicFields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);
        Assert.Equal(20, dynamicFields["Array"].GetProperty("elementTag").GetInt32());
        Assert.Equal(20, dynamicFields["List"].GetProperty("elementTag").GetInt32());
        Assert.Equal(20, dynamicFields["Set"].GetProperty("elementTag").GetInt32());
        Assert.Equal(20, dynamicFields["Map"].GetProperty("valueTag").GetInt32());
        Assert.All(
            new[] { "Array", "List", "Set", "Map" },
            name => Assert.Equal("ReferenceGame.IAbility", dynamicFields[name]
                .GetProperty("referenceContract").GetProperty("declaredType").GetString()));

        JsonElement holders = dynamicFields["Holders"];
        Assert.Equal(19, holders.GetProperty("elementTag").GetInt32());
        Assert.Equal(JsonValueKind.Null, holders.GetProperty("referenceContract").ValueKind);
        JsonElement nestedLeaf = holders.GetProperty("elementLayout").EnumerateArray()
            .Single(leaf => leaf.GetProperty("path").GetString() == "Nested");
        Assert.Equal(20, nestedLeaf.GetProperty("tag").GetInt32());
        Assert.Equal("ReferenceGame.IAbility", nestedLeaf
            .GetProperty("referenceContract").GetProperty("declaredType").GetString());
        JsonElement countLeaf = holders.GetProperty("elementLayout").EnumerateArray()
            .Single(leaf => leaf.GetProperty("path").GetString() == "Count");
        Assert.Equal(JsonValueKind.Null, countLeaf.GetProperty("referenceContract").ValueKind);

        string[] abilityImplementers = fixedFields["Current"]
            .GetProperty("referenceContract")
            .GetProperty("implementers")
            .EnumerateArray()
            .Select(implementer => implementer.GetProperty("fullName").GetString()!)
            .ToArray();
        Assert.Equal(new[] { "ReferenceGame.Fire", "ReferenceGame.Ice" }, abilityImplementers);

        string descriptorSource = Assert.Single(
                result.GeneratedSources,
                generated => generated.HintName == "GeneratedDescriptorManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument descriptor = JsonDocument.Parse(
            ExtractGeneratedVerbatimString(descriptorSource, "DescriptorManifestJson"));
        Assert.Equal(2, descriptor.RootElement.GetProperty("schemaVersion").GetInt32());
        Dictionary<string, JsonElement> descriptorFields = Assert.Single(
                descriptor.RootElement.GetProperty("components").EnumerateArray())
            .GetProperty("fields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);
        string abilityDescriptor = ReferenceDescriptorJson(
            "ReferenceGame.IAbility",
            "ReferenceGame.Fire",
            "ReferenceGame.Ice");
        Assert.Equal(abilityDescriptor, descriptorFields["Current"].GetProperty("ty").GetRawText());
        Assert.Equal(abilityDescriptor, descriptorFields["Array"]
            .GetProperty("ty").GetProperty("element").GetRawText());
        Assert.Equal(abilityDescriptor, descriptorFields["Map"]
            .GetProperty("ty").GetProperty("element").GetProperty("fields")[1]
            .GetProperty("ty").GetRawText());
        Assert.Equal(abilityDescriptor, descriptorFields["Data"]
            .GetProperty("ty").GetProperty("fields")[0].GetProperty("ty").GetRawText());
        Assert.Equal(abilityDescriptor, descriptorFields["Holders"]
            .GetProperty("ty").GetProperty("element").GetProperty("fields")[0]
            .GetProperty("ty").GetRawText());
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
        Assert.Contains(referenceDiagnostics, diagnostic => diagnostic.Id == "ACACIA012" &&
            diagnostic.GetMessage().Contains("ValueThing", StringComparison.Ordinal));
        Assert.Contains(referenceDiagnostics, diagnostic => diagnostic.Id == "ACACIA013" &&
            diagnostic.GetMessage().Contains("GenericThing", StringComparison.Ordinal));
        Assert.Contains(referenceDiagnostics, diagnostic => diagnostic.Id == "ACACIA013" &&
            diagnostic.GetMessage().Contains("MissingSerializable", StringComparison.Ordinal));
        Assert.Contains(referenceDiagnostics, diagnostic => diagnostic.Id == "ACACIA013" &&
            diagnostic.GetMessage().Contains("MissingFactory", StringComparison.Ordinal));
        Assert.Contains(referenceDiagnostics, diagnostic => diagnostic.Id == "ACACIA013" &&
            diagnostic.GetMessage().Contains("Dictionary reference keys", StringComparison.Ordinal));
        Assert.Contains(referenceDiagnostics, diagnostic => diagnostic.Id == "ACACIA012" &&
            diagnostic.GetMessage().Contains("System.Int32", StringComparison.Ordinal));
        Assert.Equal(2, referenceDiagnostics.Count(diagnostic => diagnostic.Id == "ACACIA014"));
        Assert.DoesNotContain(
            diagnostics,
            diagnostic => diagnostic.Id == "ACACIA014" &&
                (diagnostic.GetMessage().Contains("ValidNull", StringComparison.Ordinal) ||
                    diagnostic.GetMessage().Contains("ValidDefault", StringComparison.Ordinal)));
    }

    [Fact]
    public void BehaviourGenerator_RejectsReferenceFactoriesThatGeneratedCodeCannotName()
    {
        const string userCode = """
            using System;
            using Acacia.Engine;

            namespace ReferenceAccessibility;

            public interface IThing { }

            public class HiddenImplementations
            {
                [Serializable]
                private sealed class PrivateThing : IThing { }

                [Serializable]
                protected sealed class ProtectedThing : IThing { }
            }

            public partial class Broken : AcaciaScript
            {
                [Reference] public IThing? Value;
            }
            """;

        RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic[] inaccessible = diagnostics
            .Where(diagnostic => diagnostic.Id == "ACACIA013" &&
                diagnostic.GetMessage().Contains(
                    "accessible parameterless constructor",
                    StringComparison.Ordinal))
            .ToArray();
        Assert.Equal(2, inaccessible.Length);
        Assert.Contains(inaccessible, diagnostic =>
            diagnostic.GetMessage().Contains("PrivateThing", StringComparison.Ordinal));
        Assert.Contains(inaccessible, diagnostic =>
            diagnostic.GetMessage().Contains("ProtectedThing", StringComparison.Ordinal));
    }

    [Fact]
    public void BehaviourGenerator_RejectsReferenceIdentityInsideDictionaryKeyLayout()
    {
        const string userCode = """
            using System;
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace ReferenceKeyErrors;

            public interface IAbility { }
            [Serializable] public sealed class Ability : IAbility { }

            [Serializable]
            public struct Key
            {
                [Reference] public IAbility? Nested;
            }

            public partial class Broken : AcaciaScript
            {
                [Reference] public Dictionary<Key, IAbility>? Values;
            }
            """;

        RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic diagnostic = Assert.Single(
            diagnostics.Where(candidate => candidate.Id == "ACACIA013"));
        Assert.Contains("Dictionary reference keys are forbidden", diagnostic.GetMessage(), StringComparison.Ordinal);
        Assert.Contains("Key.Nested", diagnostic.GetMessage(), StringComparison.Ordinal);
    }

    [Fact]
    public void BehaviourGenerator_RejectsLossyReferenceLayoutsAndCollectionShapes()
    {
        const string userCode = """
            using System;
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace ReferenceLayoutErrors;

            public interface IThing { }

            [Serializable]
            public sealed class BadThing : IThing
            {
                public object Lost = new();
                public Dictionary<ReferenceKey, int> Hidden = new();
            }

            [Serializable]
            public struct ReferenceKey
            {
                [Reference] public IThing? Ref;
            }

            public struct UnsupportedKey
            {
                public int Value;
            }

            public partial class Broken : AcaciaScript
            {
                [Reference] public IThing? Value;
                [Reference] public Dictionary<UnsupportedKey, IThing>? Values;
            }
            """;

        RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic[] referenceDiagnostics = diagnostics
            .Where(diagnostic => diagnostic.Id == "ACACIA013")
            .ToArray();
        Assert.Contains(referenceDiagnostics, diagnostic =>
            diagnostic.GetMessage().Contains("BadThing.Lost", StringComparison.Ordinal) &&
            diagnostic.GetMessage().Contains("System.Object", StringComparison.Ordinal));
        Assert.Contains(referenceDiagnostics, diagnostic =>
            diagnostic.GetMessage().Contains("BadThing.Hidden", StringComparison.Ordinal) &&
            diagnostic.GetMessage().Contains("RID mini-layout", StringComparison.Ordinal));
        Assert.Contains(referenceDiagnostics, diagnostic =>
            diagnostic.GetMessage().Contains("Values", StringComparison.Ordinal) &&
            diagnostic.GetMessage().Contains("dictionary key type", StringComparison.Ordinal));
    }

    [Fact]
    public void BehaviourGenerator_RejectsOnlyHiddenOrInaccessibleInheritedReferenceState()
    {
        const string userCode = """
            using System;
            using Acacia.Engine;

            namespace ReferenceInheritanceErrors;

            public interface IThing { }

            [Serializable]
            public class BaseThing
            {
                public int Value;
                public int Stable;
                [SerializeField] private int Secret;
            }

            [Serializable]
            public sealed class Thing : BaseThing, IThing
            {
                public new int Value;
            }

            public partial class Broken : AcaciaScript
            {
                [Reference] public IThing? Value;
            }
            """;

        RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic[] referenceDiagnostics = diagnostics
            .Where(diagnostic => diagnostic.Id == "ACACIA013")
            .ToArray();
        Assert.Contains(referenceDiagnostics, diagnostic =>
            diagnostic.GetMessage().Contains("BaseThing.Value", StringComparison.Ordinal) &&
            diagnostic.GetMessage().Contains("hidden", StringComparison.Ordinal));
        Assert.Contains(referenceDiagnostics, diagnostic =>
            diagnostic.GetMessage().Contains("BaseThing.Secret", StringComparison.Ordinal) &&
            diagnostic.GetMessage().Contains("inaccessible", StringComparison.Ordinal));
        Assert.DoesNotContain(referenceDiagnostics, diagnostic =>
            diagnostic.GetMessage().Contains("BaseThing.Stable", StringComparison.Ordinal));
    }

    [Fact]
    public void BehaviourGenerator_AcceptsClosedGenericDeclaredReferenceContract()
    {
        const string userCode = """
            using System;
            using Acacia.Engine;

            namespace ReferenceContractErrors;

            public interface IBox<T> { }
            [Serializable] public sealed class IntBox : IBox<int> { }

            public partial class Broken : AcaciaScript
            {
                [Reference] public IBox<int>? Box;
                [Reference] public string? Text;
            }
            """;

        RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);

        Assert.DoesNotContain(diagnostics, diagnostic =>
            diagnostic.GetMessage().Contains("IBox", StringComparison.Ordinal));
        Assert.Contains(diagnostics, diagnostic =>
            diagnostic.GetMessage().Contains("System.String", StringComparison.Ordinal));
    }

    [Fact]
    public void BehaviourGenerator_ClosesGenericImplementersFromClosedContractsDeterministically()
    {
        const string userCode = """
            using System;
            using Acacia.Engine;

            namespace GenericReferenceGame;

            public interface IBox<T> { }

            [Serializable]
            public class Box<T> : IBox<T>
            {
                public int Count;
                public string Label = "box";
            }

            public partial class Owner : AcaciaScript
            {
                [Reference] public IBox<int>? IntBox;
                [Reference] public IBox<string>? StringBox;
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out Compilation outputCompilation,
            out ImmutableArray<Diagnostic> diagnostics);

        Assert.DoesNotContain(diagnostics, diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error);

        string manifestSource = Assert.Single(
                result.GeneratedSources,
                generated => generated.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument manifest = JsonDocument.Parse(
            ExtractGeneratedConstString(manifestSource, "Json"));
        string[] referenceTypes = manifest.RootElement
            .GetProperty("referenceTypes")
            .EnumerateArray()
            .Select(type => type.GetProperty("fullName").GetString()!)
            .ToArray();
        Assert.Equal(
            new[]
            {
                "GenericReferenceGame.Box<System.Int32>",
                "GenericReferenceGame.Box<System.String>",
            },
            referenceTypes);
        Assert.All(
            manifest.RootElement.GetProperty("referenceTypes").EnumerateArray(),
            type => Assert.Equal(
                XxHash64.Hash(Encoding.UTF8.GetBytes(
                    type.GetProperty("fullName").GetString()!)),
                type.GetProperty("typeId").GetUInt64()));

        string factory = Assert.Single(
                result.GeneratedSources,
                generated => generated.HintName == "ReferenceFactoryRegistration.g.cs")
            .SourceText.ToString();
        Assert.Contains("new global::GenericReferenceGame.Box<int>()", factory, StringComparison.Ordinal);
        Assert.Contains("new global::GenericReferenceGame.Box<string>()", factory, StringComparison.Ordinal);
    }

    [Fact]
    public void BehaviourGenerator_ClosesNestedGenericImplementerWithConstructedArgument()
    {
        const string userCode = """
            using System;
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace NestedGenericReferenceGame;

            public interface IBox<TOuter, TInner> { }

            public static class Container<TOuter>
            {
                [Serializable]
                public sealed class Payload<TInner> : IBox<TOuter, TInner>
                {
                    public int Count = 7;
                }
            }

            public partial class Owner : AcaciaScript
            {
                [Reference]
                public IBox<int, List<long>>? Value;
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out Compilation outputCompilation,
            out ImmutableArray<Diagnostic> diagnostics);

        Assert.DoesNotContain(diagnostics, diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error);

        string manifestSource = Assert.Single(
                result.GeneratedSources,
                generated => generated.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument manifest = JsonDocument.Parse(
            ExtractGeneratedConstString(manifestSource, "Json"));
        JsonElement referenceType = Assert.Single(
            manifest.RootElement.GetProperty("referenceTypes").EnumerateArray());
        Assert.Equal(
            "NestedGenericReferenceGame.Container<System.Int32>.Payload<System.Collections.Generic.List<System.Int64>>",
            referenceType.GetProperty("fullName").GetString());

        string factory = Assert.Single(
                result.GeneratedSources,
                generated => generated.HintName == "ReferenceFactoryRegistration.g.cs")
            .SourceText.ToString();
        Assert.Contains(
            "new global::NestedGenericReferenceGame.Container<int>.Payload<global::System.Collections.Generic.List<long>>()",
            factory,
            StringComparison.Ordinal);
    }

    [Fact]
    public void BehaviourGenerator_RejectsRidLeavesInUnmarkedDictionaryKeys()
    {
        const string userCode = """
            using System;
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace ReferenceKeyErrors;

            public interface IThing { }
            [Serializable] public sealed class Thing : IThing { }

            [Serializable]
            public struct Key
            {
                [Reference] public IThing? Ref;
            }

            public partial class Broken : AcaciaScript
            {
                public Dictionary<Key, int>? Map;
            }
            """;

        RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic diagnostic = Assert.Single(
            diagnostics.Where(candidate => candidate.Id == "ACACIA009"));
        Assert.Contains("Map.key.Ref", diagnostic.GetMessage(), StringComparison.Ordinal);
        Assert.Contains("RID dictionary keys are forbidden", diagnostic.GetMessage(), StringComparison.Ordinal);
    }

    [Fact]
    public void BehaviourGenerator_ReportsReferenceTypeAliasCollisionWithScriptType()
    {
        const string userCode = """
            using System;
            using Acacia.Engine;

            namespace ReferenceAliasCollision;

            public interface IValue { }

            [Serializable, RenamedFrom("ReferenceAliasCollision.Script")]
            public sealed class Value : IValue { }

            public partial class Script : AcaciaScript
            {
                [Reference] public IValue? Current;
            }
            """;

        RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic diagnostic = Assert.Single(
            diagnostics.Where(candidate => candidate.Id == "ACACIA011"));
        Assert.Contains("ReferenceAliasCollision.Script", diagnostic.GetMessage(), StringComparison.Ordinal);
        Assert.Contains("ReferenceAliasCollision.Value", diagnostic.GetMessage(), StringComparison.Ordinal);
    }

    [Fact]
    public void BehaviourGenerator_LeavesUnmarkedPolymorphicFieldsInTierFour()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace UnmarkedReference;

            public interface IAbility { }
            public partial class Broken : AcaciaScript
            {
                public IAbility? Value;
            }
            """;

        RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);

        Assert.Contains(diagnostics, diagnostic => diagnostic.Id == "ACACIA002");
        Assert.DoesNotContain(
            diagnostics,
            diagnostic => diagnostic.Id is "ACACIA012" or "ACACIA013" or "ACACIA014");
    }

    [Fact]
    public void XxHash64_DifferentInputs_ProduceDifferentHashes()
    {
        byte[] a = Encoding.UTF8.GetBytes("TestScript");
        byte[] b = Encoding.UTF8.GetBytes("OtherScript");
        Assert.NotEqual(XxHash64.Hash(a), XxHash64.Hash(b));
    }

    [Fact]
    public void XxHash64_TestScript_IsNonZero()
    {
        byte[] input = Encoding.UTF8.GetBytes("TestScript");
        ulong hash = XxHash64.Hash(input);
        Assert.NotEqual(0UL, hash);
    }

    [Fact]
    public void XxHash64_FullyQualifiedName_IsNonZero()
    {
        byte[] input = Encoding.UTF8.GetBytes("MyGame.Scripts.PlayerController");
        ulong hash = XxHash64.Hash(input);
        Assert.NotEqual(0UL, hash);
    }

    [Fact]
    public void XxHash64_LargeInput_Works()
    {
        byte[] input = new byte[64];
        for (int i = 0; i < input.Length; i++)
        {
            input[i] = (byte)(i & 0xFF);
        }
        ulong hash = XxHash64.Hash(input);
        Assert.NotEqual(0UL, hash);
    }

    [Fact]
    public void InputActionsGenerator_EmitsCachedTypedActionHandles()
    {
        const string asset = """
type = "InputActionMapAsset"

[maps.Gameplay.actions.Jump]
type = "Button"

[maps.Gameplay.actions.Move]
type = "Vector2"

[maps.Gameplay.actions.Any]
type = "PassThrough"
""";

        SyntaxTree tree = CSharpSyntaxTree.ParseText("namespace Test { }");
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "InputGeneratorTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        var additionalText = new InMemoryAdditionalText("/tmp/input.acaciadata", asset);
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new InputActionsGenerator().AsSourceGenerator() },
            additionalTexts: new[] { additionalText });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult generated = Assert.Single(result.GeneratedSources);
        string source = generated.SourceText.ToString();

        Assert.Contains("private static readonly InputAction<bool> s_Jump = Input.ResolveAction(\"Gameplay/Jump\", InputTypes.Button);", source);
        Assert.Contains("public static InputAction<bool> Jump => s_Jump;", source);
        Assert.Contains("private static readonly InputAction<Vector2> s_Move = Input.ResolveAction(\"Gameplay/Move\", InputTypes.Vector2);", source);
        Assert.Contains("private static readonly InputAction<InputValue> s_Any = Input.ResolveAction(\"Gameplay/Any\", InputTypes.Value);", source);
        Assert.DoesNotContain("InputButtonAction", source);
        Assert.DoesNotContain("InputVector2Action", source);
    }

    [Fact]
    public void InputActionsGenerator_EmitsEditorDeclaredValueTypes()
    {
        const string asset = """
type = "InputActionMapAsset"

[valueTypes.HandJoint]
actuation = { field = "Tracked", equals = true }
fields = [
  { name = "Position", type = "Vector3" },
  { name = "Rotation", type = "Quaternion" },
  { name = "Tracked", type = "Button" },
]

[maps.XR.actions.LeftIndexTip]
type = "PassThrough"
value = "HandJoint"
""";

        SyntaxTree tree = CSharpSyntaxTree.ParseText("namespace Test { }");
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "InputGeneratorTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        var additionalText = new InMemoryAdditionalText("/tmp/input.acaciadata", asset);
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new InputActionsGenerator().AsSourceGenerator() },
            additionalTexts: new[] { additionalText });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult generated = Assert.Single(result.GeneratedSources);
        string source = generated.SourceText.ToString();
        ulong typeId = XxHash64.Hash(Encoding.UTF8.GetBytes("Acacia.InputValueType:HandJoint"));
        ulong schemaHash = XxHash64.Hash(Encoding.UTF8.GetBytes(
            "Acacia.InputValueSchema:HandJoint\0Position:Vector3\0Rotation:Quaternion\0Tracked:bool"));

        Assert.Contains("public readonly struct HandJoint", source);
        Assert.Contains("public Vector3 Position { get; }", source);
        Assert.Contains("public Quaternion Rotation { get; }", source);
        Assert.Contains("public bool Tracked { get; }", source);
        Assert.Contains("public static class ValueTypes", source);
        Assert.Contains("public static InputValueType<HandJoint> HandJoint { get; }", source);
        Assert.Contains(
            $"InputValueType<HandJoint>.Custom(\"HandJoint\", {typeId}UL, {schemaHash}UL, 29, TryReadHandJoint);",
            source);
        Assert.Contains($"value.TryGetCustom({typeId}UL, {schemaHash}UL", source);
        Assert.Contains(", 29, TryReadHandJoint);", source);
        Assert.Contains("memory.Length != 29", source);
        Assert.Contains("private static readonly InputAction<HandJoint> s_LeftIndexTip = Input.ResolveAction(\"XR/LeftIndexTip\", Actions.ValueTypes.HandJoint);", source);
    }

    [Fact]
    public void XxHash3_MatchesRustReferenceVectors()
    {
        // Reference vectors taken from xxhash-rust's xxh3::xxh3_64.
        // Locked here to detect drift between the C# generator and the Rust
        // derive used by acacia-net.
        Assert.Equal(0x2D06800538D394C2UL, XxHash3.Hash(Array.Empty<byte>()));
        Assert.Equal(0xE6C632B61E964E1FUL, XxHash3.Hash(Encoding.UTF8.GetBytes("a")));
        Assert.Equal(0x9555E8555C62DCFDUL, XxHash3.Hash(Encoding.UTF8.GetBytes("hello")));
        // Locks to the same snapshot that core/message.rs:message_type_id_snapshot_locked_value asserts.
        Assert.Equal(0x7B449B1AB6E5C385UL, XxHash3.Hash(Encoding.UTF8.GetBytes("acacia_net::core::message::SnapshotProbe")));
    }

    [Fact]
    public void NetworkingGenerator_EmitsMessageTypeIdAndCodecs()
    {
        const string userCode = """
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace MyGame.Combat
            {
                [NetMessage(Channel = ChannelKind.Unreliable)]
                public struct RequestFire : INetMessage
                {
                    public uint Sequence;
                    public float Damage;
                }

                [NetMessage]
                public struct ChatMessage : INetMessage
                {
                    public string Text;
                    public List<int> Mentions;
                }
            }

            namespace MyGame.Player
            {
                public class PlayerState : AcaciaScript
                {
                    [Replicated] public float Health;
                }

                [ServerOnly]
                public class EnemyAI : AcaciaScript { }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "NetworkingGeneratorTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary, allowUnsafe: true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(new NetworkingGenerator());
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult generated = Assert.Single(result.GeneratedSources);
        string source = generated.SourceText.ToString();

        // MessageTypeId hashes match xxh3-64 of the namespace-qualified path
        // (validated against the Rust derive's input convention).
        ulong requestFireHash = XxHash3.HashUtf8("MyGame.Combat::RequestFire");
        ulong chatMessageHash = XxHash3.HashUtf8("MyGame.Combat::ChatMessage");

        Assert.Contains($"public const ulong MessageTypeId = 0x{requestFireHash:X16}UL;", source);
        Assert.Contains($"public const ulong MessageTypeId = 0x{chatMessageHash:X16}UL;", source);
        Assert.Contains($"new MessageEntry(0x{requestFireHash:X16}UL, \"MyGame.Combat::RequestFire\", \"MyGame.Combat.RequestFire\", 2, 0),", source);
        Assert.Contains("(global::Acacia.Engine.ChannelKind)2,", source);
        Assert.Contains("internal static class RequestFire_Net", source);
        Assert.Contains("internal static class ChatMessage_Net", source);
        Assert.Contains("public static byte[] Encode(in global::MyGame.Combat.RequestFire message)", source);
        Assert.Contains("public static global::MyGame.Combat.RequestFire Decode(ReadOnlySpan<byte> bytes)", source);
        Assert.Contains("if (!r.IsExhausted)", source);
        // String encoding uses bincode-compatible WriteString (u64-LE length + UTF-8 bytes).
        Assert.Contains("w.WriteString(message.Text);", source);
        // List<int> encoding uses bincode-compatible u64-LE length prefix.
        Assert.Contains("w.WriteSeqLen(__c);", source);
        Assert.DoesNotContain("ReplicatedFieldEntry", source, StringComparison.Ordinal);
        Assert.DoesNotContain("NetworkIdentityRequiredScriptIds", source, StringComparison.Ordinal);
        Assert.DoesNotContain("MyGame.Player.PlayerState", source, StringComparison.Ordinal);
        // [ServerOnly] class is recorded so the runtime can mask callbacks on the wrong side.
        Assert.Contains("MyGame.Player.EnemyAI", source);
        Assert.Contains("public static byte ScriptSide(ulong scriptTypeId)", source);
        // The module initializer wires registration at assembly load.
        Assert.Contains("[ModuleInitializer]", source);
        Assert.Contains("NetworkRegistration.RegisterAll()", source);
    }

    [Fact]
    public void NetworkingGenerator_RejectsClassNetMessages()
    {
        const string userCode = """
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace MyGame.Combat
            {
                [NetMessage]
                public class BadMessage : INetMessage
                {
                    public uint Sequence;
                }
            }
            """;

        GeneratorRunResult result = RunNetworkingGenerator(
            userCode,
            out Compilation outputCompilation,
            out var diagnostics);

        Assert.Contains(diagnostics.Concat(outputCompilation.GetDiagnostics()), d => d.Id == "ACACIA105");
        Assert.Empty(result.GeneratedSources);
    }

    [Fact]
    public void NetworkingGenerator_RejectsNetMessagesWithoutMarkerInterface()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame.Combat
            {
                [NetMessage]
                public struct MissingMarker
                {
                    public uint Sequence;
                }
            }
            """;

        GeneratorRunResult result = RunNetworkingGenerator(
            userCode,
            out Compilation outputCompilation,
            out var diagnostics);

        Assert.Contains(diagnostics.Concat(outputCompilation.GetDiagnostics()), d => d.Id == "ACACIA106");
        Assert.Empty(result.GeneratedSources);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_EntryAssemblyBootstrap_InstallsPluginResolver()
    {
        const string userCode = """
            namespace Acacia.Engine
            {
                public abstract class AcaciaScript { }
            }

            namespace MyGame
            {
                public class Player : Acacia.Engine.AcaciaScript { }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorBootstrapTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        // The acacia CLI marks the leaf game csproj with
        // <AcaciaEntryAssembly>true</AcaciaEntryAssembly>, which surfaces to the
        // generator as build_property.AcaciaEntryAssembly. Only the entry assembly
        // emits GeneratedRuntimeBootstrap (the FFI surface); library assemblies get
        // a public registration facade instead.
        var optionsProvider = new TestAnalyzerConfigOptionsProvider(
            new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
            {
                ["build_property.AcaciaGameAssembly"] = "true",
                ["build_property.AcaciaEntryAssembly"] = "true",
            });

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() },
            optionsProvider: optionsProvider);
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult bootstrap = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "GeneratedRuntimeBootstrap.g.cs");
        string source = bootstrap.SourceText.ToString();

        // The module initializer installs the per-assembly plugin import
        // resolver on the user game assembly.
        Assert.Contains("[System.Runtime.CompilerServices.ModuleInitializer]", source);
        Assert.Contains(
            "ScriptBridge.InstallPluginResolver(typeof(GeneratedRuntimeBootstrap).Assembly);",
            source);
        Assert.Contains(
            "public static uint NativeDispatchPacket(nint packetPtr, uint packetLen) =>",
            source);
        Assert.Contains("ScriptBridge.InvokeDispatchPacket(packetPtr, packetLen);", source);
        Assert.Contains("return 5;", source);
        foreach (string removed in new[]
        {
            "NativeOnReferencesCollected",
            "NativeOnCollision3D",
            "NativeOnTrigger3D",
            "NativeOnCollision2D",
            "NativeOnTrigger2D",
            "managed_on_collision_3d",
            "managed_on_trigger_3d",
            "managed_on_collision_2d",
            "managed_on_trigger_2d",
        })
        {
            Assert.DoesNotContain(removed, source);
        }
    }

    [Fact]
    public void BehaviourRegistrationGenerator_LibraryAssembly_EmitsFacadeNotBootstrap()
    {
        const string userCode = """
            namespace Acacia.Engine
            {
                public abstract class AcaciaScript { }
            }

            namespace MyLib
            {
                public class Enemy : Acacia.Engine.AcaciaScript { }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "MyLib",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        // A referenced library game csproj sets AcaciaGameAssembly but NOT
        // AcaciaEntryAssembly: it must NOT emit the FFI bootstrap (that would be a
        // duplicate native export in the final link), only the public facade the
        // entry drives.
        var optionsProvider = new TestAnalyzerConfigOptionsProvider(
            new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
            {
                ["build_property.AcaciaGameAssembly"] = "true",
            });

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() },
            optionsProvider: optionsProvider);
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        Assert.DoesNotContain(
            result.GeneratedSources,
            s => s.HintName == "GeneratedRuntimeBootstrap.g.cs");

        GeneratedSourceResult facade = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "AcaciaGeneratedModule.g.cs");
        string source = facade.SourceText.ToString();
        Assert.Contains("namespace Acacia.Generated.Modules.", source);
        Assert.Contains("public static class AcaciaGeneratedModule", source);
        Assert.Contains("public static void RegisterScriptsForNativeHost()", source);
        Assert.Contains("global::Acacia.Engine.ScriptRegistration.RegisterAll();", source);
        Assert.Contains("public static void RegisterReferenceFactories()", source);
        Assert.Contains("global::Acacia.Engine.GeneratedReferenceFactoryRegistration.RegisterAll();", source);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_ReferenceOnlyLibrary_EmitsEmptyParticipatingFacade()
    {
        const string userCode = """
            using System;

            namespace ReferenceOnlyLib;

            [Serializable]
            internal sealed class Payload
            {
            }
            """;

        CSharpCompilation compilation = CSharpCompilation.Create(
            "ReferenceOnlyLib",
            new[] { CSharpSyntaxTree.ParseText(userCode) },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));
        var optionsProvider = new TestAnalyzerConfigOptionsProvider(
            new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
            {
                ["build_property.AcaciaGameAssembly"] = "true",
            });

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() },
            optionsProvider: optionsProvider);
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out _,
            out ImmutableArray<Diagnostic> diagnostics);

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        Assert.DoesNotContain(
            result.GeneratedSources,
            generated => generated.HintName == "GeneratedRuntimeBootstrap.g.cs");

        string factorySource = Assert.Single(
                result.GeneratedSources,
                generated => generated.HintName == "ReferenceFactoryRegistration.g.cs")
            .SourceText.ToString();
        Assert.Contains("internal static void RegisterAll()", factorySource, StringComparison.Ordinal);
        Assert.DoesNotContain(
            "ScriptReferenceRuntime.RegisterFactory(",
            factorySource,
            StringComparison.Ordinal);
        Assert.DoesNotContain("ReferenceOnlyLib.Payload", factorySource, StringComparison.Ordinal);

        string facadeSource = Assert.Single(
                result.GeneratedSources,
                generated => generated.HintName == "AcaciaGeneratedModule.g.cs")
            .SourceText.ToString();
        Assert.Contains("public static void RegisterReferenceFactories()", facadeSource);
        Assert.Contains(
            "global::Acacia.Engine.GeneratedReferenceFactoryRegistration.RegisterAll();",
            facadeSource,
            StringComparison.Ordinal);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_EntryBootstrap_DrivesReferencedModuleFacade()
    {
        MetadataReference engine = FakeEngineReference();
        MetadataReference library = CompileReference(
            "MyLib",
            """
            namespace MyLib
            {
                public class Enemy : Acacia.Engine.AcaciaScript { }
            }

            namespace Acacia.Generated.Modules.MyLib_abcdef01
            {
                public static class AcaciaGeneratedModule
                {
                    public static void RegisterScriptsForNativeHost() { }
                    public static void RegisterScriptFactoriesManagedOnly() { }
                    public static void RegisterReferenceFactories() { }
                    public static void RegisterData() { }
                    public static void RegisterSerializers() { }
                }
            }
            """,
            engine);

        SyntaxTree tree = CSharpSyntaxTree.ParseText("""
            namespace MyGame
            {
                public class Player : Acacia.Engine.AcaciaScript { }
            }
            """);
        List<MetadataReference> references = CoreReferencesWithoutEngine();
        references.Add(engine);
        references.Add(library);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "MyGame",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        var optionsProvider = new TestAnalyzerConfigOptionsProvider(
            new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
            {
                ["build_property.AcaciaGameAssembly"] = "true",
                ["build_property.AcaciaEntryAssembly"] = "true",
            });

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() },
            optionsProvider: optionsProvider);
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Id == "ACACIA006");

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult bootstrap = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "GeneratedRuntimeBootstrap.g.cs");
        string source = bootstrap.SourceText.ToString();

        Assert.Contains(
            "global::Acacia.Generated.Modules.MyLib_abcdef01.AcaciaGeneratedModule.RegisterScriptsForNativeHost();",
            source);
        Assert.Contains(
            "global::Acacia.Generated.Modules.MyLib_abcdef01.AcaciaGeneratedModule.RegisterData();",
            source);
        Assert.Contains(
            "global::Acacia.Generated.Modules.MyLib_abcdef01.AcaciaGeneratedModule.RegisterSerializers();",
            source);
        Assert.Contains(
            "global::Acacia.Generated.Modules.MyLib_abcdef01.AcaciaGeneratedModule.RegisterScriptFactoriesManagedOnly();",
            source);
        Assert.Contains(
            "global::Acacia.Generated.Modules.MyLib_abcdef01.AcaciaGeneratedModule.RegisterReferenceFactories();",
            source);
        Assert.Equal(
            3,
            source.Split("GeneratedReferenceFactoryRegistration.RegisterAll();").Length - 1);
        Assert.Equal(
            3,
            source.Split(
                "global::Acacia.Generated.Modules.MyLib_abcdef01.AcaciaGeneratedModule.RegisterReferenceFactories();")
                .Length - 1);
        int referenceFactoryRegistration = source.IndexOf(
            "GeneratedReferenceFactoryRegistration.RegisterAll();",
            StringComparison.Ordinal);
        int fieldMapValidation = source.IndexOf(
            "ScriptRuntime.LoadFieldMapForRegisteredScripts();",
            StringComparison.Ordinal);
        Assert.InRange(referenceFactoryRegistration, 0, fieldMapValidation - 1);
        int registrationBegin = source.IndexOf(
            "ScriptRuntime.BeginScriptRegistration();",
            StringComparison.Ordinal);
        Assert.InRange(registrationBegin, 0, referenceFactoryRegistration - 1);
        int entryRegistration = source.IndexOf(
            "ScriptRegistration.RegisterAll();",
            registrationBegin,
            StringComparison.Ordinal);
        int moduleRegistration = source.IndexOf(
            "global::Acacia.Generated.Modules.MyLib_abcdef01.AcaciaGeneratedModule.RegisterScriptsForNativeHost();",
            entryRegistration,
            StringComparison.Ordinal);
        Assert.InRange(referenceFactoryRegistration, registrationBegin + 1, entryRegistration - 1);
        Assert.InRange(entryRegistration, registrationBegin + 1, moduleRegistration - 1);
        Assert.InRange(moduleRegistration, entryRegistration + 1, fieldMapValidation - 1);
        int managedOnly = source.IndexOf(
            "private static void InitializeManagedOnly()",
            StringComparison.Ordinal);
        int managedReferenceFactories = source.IndexOf(
            "GeneratedReferenceFactoryRegistration.RegisterAll();",
            managedOnly,
            StringComparison.Ordinal);
        Assert.InRange(managedReferenceFactories, managedOnly + 1, source.Length - 1);
        Assert.DoesNotContain("ScriptRuntime.BeginManagedRegistration();", source);

        int browserBootstrap = source.IndexOf(
            "internal static int InitializeForAcaciaBrowserHostManaged()",
            StringComparison.Ordinal);
        int browserBegin = source.IndexOf(
            "ScriptRuntime.BeginScriptRegistration();",
            browserBootstrap,
            StringComparison.Ordinal);
        int browserReferenceFactories = source.IndexOf(
            "GeneratedReferenceFactoryRegistration.RegisterAll();",
            browserBegin,
            StringComparison.Ordinal);
        int browserScripts = source.IndexOf(
            "ScriptRegistration.RegisterAll();",
            browserReferenceFactories,
            StringComparison.Ordinal);
        int browserRegistrationCommit = source.IndexOf(
            "ScriptRuntime.CommitScriptRegistration();",
            browserScripts,
            StringComparison.Ordinal);
        Assert.InRange(browserBegin, browserBootstrap + 1, browserReferenceFactories - 1);
        Assert.InRange(browserReferenceFactories, browserBegin + 1, browserScripts - 1);
        Assert.InRange(
            browserScripts,
            browserReferenceFactories + 1,
            browserRegistrationCommit - 1);
        Assert.DoesNotContain(
            "ScriptRuntime.LoadFieldMapForRegisteredScripts();",
            source[browserBootstrap..]);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_EntryBootstrap_ReportsUnwovenReferencedGameAssembly()
    {
        MetadataReference engine = FakeEngineReference();
        MetadataReference library = CompileReference(
            "OutsideLib",
            """
            namespace OutsideLib
            {
                public class Ghost : Acacia.Engine.AcaciaScript { }
            }
            """,
            engine);

        SyntaxTree tree = CSharpSyntaxTree.ParseText("""
            namespace MyGame
            {
                public class Player : Acacia.Engine.AcaciaScript { }
            }
            """);
        List<MetadataReference> references = CoreReferencesWithoutEngine();
        references.Add(engine);
        references.Add(library);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "MyGame",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        var optionsProvider = new TestAnalyzerConfigOptionsProvider(
            new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
            {
                ["build_property.AcaciaGameAssembly"] = "true",
                ["build_property.AcaciaEntryAssembly"] = "true",
            });

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() },
            optionsProvider: optionsProvider);
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out var diagnostics);

        Diagnostic outsideRoot = Assert.Single(diagnostics, d => d.Id == "ACACIA006");
        Assert.Contains("OutsideLib", outsideRoot.GetMessage());
    }

    [Fact]
    public void BehaviourRegistrationGenerator_RegistersPartialRuntimeScriptsByWorldName()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame
            {
                public partial class Player : AcaciaScript, IUpdate
                {
                    public void Update() {}
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorRuntimeNameTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult registration = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptRegistration.g.cs");
        string registrationSource = registration.SourceText.ToString();
        Assert.Contains("ScriptRuntime.RegisterManagedScriptFactory<global::MyGame.Player>", registrationSource);
        Assert.Contains(", \"MyGame.Player\",", registrationSource);
        Assert.DoesNotContain(", \"Player\",", registrationSource);

        GeneratedSourceResult factory = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptFactory.g.cs");
        string factorySource = factory.SourceText.ToString();
        Assert.Contains("case \"MyGame.Player\":", factorySource);
        Assert.DoesNotContain("case \"Player\":", factorySource);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_EmitsCanonicalDeclarationDefaultsAcrossManifests()
    {
        const string userCode = """
            #nullable enable
            using System;
            using System.Collections.Generic;
            using System.Numerics;
            using Acacia.Engine;

            namespace MyGame
            {
                public enum SpawnMode
                {
                    First = 1,
                    Second = 2,
                }

                public enum SignedMode : sbyte
                {
                    Negative = -3,
                }

                public enum WideMode : ushort
                {
                    High = 60000,
                }

                public partial class Defaults : AcaciaScript
                {
                    public float Speed = 3.5f;
                    public int Lives;
                    public bool Enabled = true;
                    public SpawnMode Mode = SpawnMode.Second;
                    public sbyte Bias = -7;
                    public ushort Capacity = 65000;
                    public char Marker = '\u03a9';
                    public SignedMode Signed = SignedMode.Negative;
                    public WideMode Wide = WideMode.High;
                    public Vector3 Position = new Vector3(1.0f, 2.0f, 3.0f);
                    public Vector2 ZeroPosition = new Vector2();
                    public Quaternion Rotation = Quaternion.Identity;
                    public Quaternion ZeroRotation = new Quaternion();
                    public Quaternion ImplicitZeroRotation;
                    public string Label = "player";
                    public string EmptyLabel = string.Empty;
                    public string? OptionalLabel;
                    public string? ExplicitNullLabel = null;
                    public int[]? NullArray;
                    public int[] ExplicitDefaultArray = default;
                    public int[] EmptyArray = Array.Empty<int>();
                    public int[] Checkpoints = new[] { 1, 0, 3 };
                    public int[] CollectionExpressionArray = [5, 8, 13];
                    public char[] Letters = new[] { 'A', 'z' };
                    public List<int>? NullList;
                    public List<int>? ExplicitNullList = null;
                    public List<int> EmptyList = new();
                    public List<int> Thresholds = new() { 2, 4, 8 };
                    public List<int> CollectionExpressionList = [3, 6, 9];
                    public HashSet<int> CollectionExpressionSet = [3, 2, 3];
                    public Dictionary<string, int> EmptyCollectionExpressionDictionary = [];
                    public AssetRef<NodeAsset> EmptyAsset = new();
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorDefaultsTest",
            new[] { tree },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation outputCompilation,
            out var diagnostics);

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(
            outputCompilation.GetDiagnostics(),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        string ecsManifestSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        string ecsManifest = ExtractGeneratedConstString(ecsManifestSource, "Json");

        Assert.Contains("\"schemaVersion\":6", ecsManifest);
        Assert.Contains("\"name\":\"Speed\",\"rustType\":\"f32\",\"size\":4,\"align\":4,\"typeTag\":0,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":3.5", ecsManifest);
        Assert.Contains("\"name\":\"Lives\",\"rustType\":\"i32\",\"size\":4,\"align\":4,\"typeTag\":1,\"replicated\":false,\"predict\":false,\"hasInitializer\":false,\"defaultValue\":0", ecsManifest);
        Assert.Contains("\"name\":\"Enabled\",\"rustType\":\"u8\",\"size\":1,\"align\":1,\"typeTag\":2,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":true", ecsManifest);
        Assert.Contains("\"name\":\"Mode\",\"rustType\":\"i32\",\"size\":4,\"align\":4,\"typeTag\":1,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":2", ecsManifest);
        Assert.Contains("\"name\":\"Bias\",\"rustType\":\"i8\",\"size\":1,\"align\":1,\"typeTag\":14,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":-7", ecsManifest);
        Assert.Contains("\"name\":\"Capacity\",\"rustType\":\"u16\",\"size\":2,\"align\":2,\"typeTag\":15,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":65000", ecsManifest);
        Assert.Contains("\"name\":\"Marker\",\"rustType\":\"u16\",\"size\":2,\"align\":2,\"typeTag\":16,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":937", ecsManifest);
        Assert.Contains("\"name\":\"Signed\",\"rustType\":\"i8\",\"size\":1,\"align\":1,\"typeTag\":14,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":-3", ecsManifest);
        Assert.Contains("\"name\":\"Wide\",\"rustType\":\"u16\",\"size\":2,\"align\":2,\"typeTag\":15,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":60000", ecsManifest);
        Assert.Contains("\"name\":\"Position\",\"rustType\":\"[f32; 3]\",\"size\":12,\"align\":4,\"typeTag\":9,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[1.0,2.0,3.0]", ecsManifest);
        Assert.Contains("\"name\":\"ZeroPosition\",\"rustType\":\"[f32; 2]\",\"size\":8,\"align\":4,\"typeTag\":8,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[0.0,0.0]", ecsManifest);
        Assert.Contains("\"name\":\"Rotation\",\"rustType\":\"[f32; 4]\",\"size\":16,\"align\":4,\"typeTag\":11,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[0.0,0.0,0.0,1.0]", ecsManifest);
        Assert.Contains("\"name\":\"ZeroRotation\",\"rustType\":\"[f32; 4]\",\"size\":16,\"align\":4,\"typeTag\":11,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[0.0,0.0,0.0,0.0]", ecsManifest);
        Assert.Contains("\"name\":\"ImplicitZeroRotation\",\"rustType\":\"[f32; 4]\",\"size\":16,\"align\":4,\"typeTag\":11,\"replicated\":false,\"predict\":false,\"hasInitializer\":false,\"defaultValue\":[0.0,0.0,0.0,0.0]", ecsManifest);
        Assert.Contains("\"name\":\"EmptyAsset\",\"rustType\":\"[u8; 16]\",\"size\":16,\"align\":1,\"typeTag\":17,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":null", ecsManifest);
        Assert.Contains("\"name\":\"Label\",\"kind\":0,\"elementTag\":0,\"keyTag\":0,\"valueTag\":13,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":\"player\"", ecsManifest);
        Assert.Contains("\"name\":\"EmptyLabel\",\"kind\":0,\"elementTag\":0,\"keyTag\":0,\"valueTag\":13,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":\"\"", ecsManifest);
        Assert.Contains("\"name\":\"OptionalLabel\",\"kind\":0,\"elementTag\":0,\"keyTag\":0,\"valueTag\":13,\"replicated\":false,\"predict\":false,\"hasInitializer\":false,\"defaultValue\":null", ecsManifest);
        Assert.Contains("\"name\":\"ExplicitNullLabel\",\"kind\":0,\"elementTag\":0,\"keyTag\":0,\"valueTag\":13,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":null", ecsManifest);
        Assert.Contains("\"name\":\"NullArray\",\"kind\":1,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\"predict\":false,\"hasInitializer\":false,\"defaultValue\":null", ecsManifest);
        Assert.Contains("\"name\":\"ExplicitDefaultArray\",\"kind\":1,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":null", ecsManifest);
        Assert.Contains("\"name\":\"EmptyArray\",\"kind\":1,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[]", ecsManifest);
        Assert.Contains("\"name\":\"Checkpoints\",\"kind\":1,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[1,0,3]", ecsManifest);
        Assert.Contains("\"name\":\"CollectionExpressionArray\",\"kind\":1,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[5,8,13]", ecsManifest);
        Assert.Contains("\"name\":\"Letters\",\"kind\":1,\"elementTag\":16,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[65,122]", ecsManifest);
        Assert.Contains("\"name\":\"NullList\",\"kind\":2,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\"predict\":false,\"hasInitializer\":false,\"defaultValue\":null", ecsManifest);
        Assert.Contains("\"name\":\"ExplicitNullList\",\"kind\":2,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":null", ecsManifest);
        Assert.Contains("\"name\":\"EmptyList\",\"kind\":2,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[]", ecsManifest);
        Assert.Contains("\"name\":\"Thresholds\",\"kind\":2,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[2,4,8]", ecsManifest);
        Assert.Contains("\"name\":\"CollectionExpressionList\",\"kind\":2,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[3,6,9]", ecsManifest);
        Assert.Contains("\"name\":\"CollectionExpressionSet\",\"kind\":4,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[3,2]", ecsManifest);
        Assert.Contains("\"name\":\"EmptyCollectionExpressionDictionary\",\"kind\":3,\"elementTag\":0,\"keyTag\":13,\"valueTag\":1,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[]", ecsManifest);

        string descriptorSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "GeneratedDescriptorManifest.g.cs")
            .SourceText.ToString();

        using var descriptorDocument = JsonDocument.Parse(
            ExtractGeneratedVerbatimString(descriptorSource, "DescriptorManifestJson"));
        var descriptorFields = descriptorDocument.RootElement.GetProperty("components")[0]
            .GetProperty("fields").EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);
        Assert.Equal(3.5, descriptorFields["Speed"].GetProperty("defaultValue").GetDouble());
        Assert.Equal("Second", descriptorFields["Mode"].GetProperty("defaultValue").GetString());
        Assert.Equal(
            new[] { 0.0, 0.0, 0.0, 0.0 },
            descriptorFields["ImplicitZeroRotation"].GetProperty("defaultValue")
                .EnumerateArray().Select(value => value.GetDouble()));
        Assert.False(descriptorFields["OptionalLabel"].TryGetProperty("defaultValue", out _));
        Assert.Empty(descriptorFields["EmptyArray"].GetProperty("defaultValue").EnumerateArray());
        Assert.Equal(
            new[] { 2, 4, 8 },
            descriptorFields["Thresholds"].GetProperty("defaultValue")
                .EnumerateArray().Select(value => value.GetInt32()));
        Assert.Equal(
            new[] { 5, 8, 13 },
            descriptorFields["CollectionExpressionArray"].GetProperty("defaultValue")
                .EnumerateArray().Select(value => value.GetInt32()));
        Assert.Equal(
            new[] { 3, 6, 9 },
            descriptorFields["CollectionExpressionList"].GetProperty("defaultValue")
                .EnumerateArray().Select(value => value.GetInt32()));
        Assert.Equal(
            new[] { 3, 2 },
            descriptorFields["CollectionExpressionSet"].GetProperty("defaultValue")
                .EnumerateArray().Select(value => value.GetInt32()));
        Assert.Equal(
            new[] { "A", "z" },
            descriptorFields["Letters"].GetProperty("defaultValue")
                .EnumerateArray().Select(value => value.GetString()));

        using var schemaDocument = JsonDocument.Parse(
            ExtractGeneratedVerbatimString(descriptorSource, "ComponentSchemasJson"));
        var schemaFields = schemaDocument.RootElement[0].GetProperty("fields").EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);
        Assert.Equal(3.5, schemaFields["Speed"].GetProperty("default_value").GetDouble());
        Assert.True(schemaFields["OptionalLabel"].GetProperty("native_default").GetBoolean());
        Assert.Equal(JsonValueKind.Null, schemaFields["OptionalLabel"].GetProperty("default_value").ValueKind);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_ReferenceDescriptorsMatchRustFixture()
    {
        const string userCode = """
            #nullable enable
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace MyGame
            {
                public abstract partial class OtherScript : AcaciaScript
                {
                }

                public partial class ReferenceHolder : AcaciaScript
                {
                    public Node? TargetNode;
                    public Camera3D? TargetCamera;
                    public OtherScript? TargetScript;
                    public Node?[]? TargetNodes;
                    public List<Camera3D?>? TargetCameras;
                    public OtherScript?[]? TargetScripts;
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorReferenceDescriptorTest",
            new[] { tree },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation outputCompilation,
            out var diagnostics);

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(
            outputCompilation.GetDiagnostics(),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        string descriptorSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "GeneratedDescriptorManifest.g.cs")
            .SourceText.ToString();

        using var descriptorDocument = JsonDocument.Parse(
            ExtractGeneratedVerbatimString(descriptorSource, "DescriptorManifestJson"));
        JsonElement descriptorComponent = Assert.Single(
            descriptorDocument.RootElement.GetProperty("components").EnumerateArray(),
            component => component.GetProperty("name").GetString() == "ReferenceHolder");
        Dictionary<string, JsonElement> descriptorTypes = descriptorComponent
            .GetProperty("fields")
            .EnumerateArray()
            .ToDictionary(
                field => field.GetProperty("name").GetString()!,
                field => field.GetProperty("ty"));

        using var schemaDocument = JsonDocument.Parse(
            ExtractGeneratedVerbatimString(descriptorSource, "ComponentSchemasJson"));
        JsonElement componentSchema = Assert.Single(
            schemaDocument.RootElement.EnumerateArray(),
            component => component.GetProperty("name").GetString() == "ReferenceHolder");
        Dictionary<string, JsonElement> componentSchemaTypes = componentSchema
            .GetProperty("fields")
            .EnumerateArray()
            .ToDictionary(
                field => field.GetProperty("name").GetString()!,
                field => field.GetProperty("field_type"));

        string fixturePath = Path.Combine(
            AppContext.BaseDirectory,
            "Fixtures",
            "reference_field_types.json");
        using var fixtureDocument = JsonDocument.Parse(File.ReadAllText(fixturePath));
        AssertGeneratedTypesMatchFixture(
            fixtureDocument.RootElement.GetProperty("descriptorTypes"),
            descriptorTypes);
        AssertGeneratedTypesMatchFixture(
            fixtureDocument.RootElement.GetProperty("componentSchemaTypes"),
            componentSchemaTypes);

        static void AssertGeneratedTypesMatchFixture(
            JsonElement expectedTypes,
            IReadOnlyDictionary<string, JsonElement> generatedTypes)
        {
            foreach (JsonProperty expected in expectedTypes.EnumerateObject())
            {
                Assert.True(
                    generatedTypes.TryGetValue(expected.Name, out JsonElement actual),
                    $"Generated manifest is missing field '{expected.Name}'.");
                Assert.True(
                    JsonElement.DeepEquals(expected.Value, actual),
                    $"Generated field type for '{expected.Name}' did not match the Rust fixture. " +
                    $"Expected {expected.Value.GetRawText()}, got {actual.GetRawText()}.");
            }
        }
    }

    [Fact]
    public void BehaviourRegistrationGenerator_ReportsConstructorWritesToSerializedFields()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame
            {
                public partial class BadDefaults : AcaciaScript
                {
                    public float Speed;
                    [SerializeField] private int _count;
                    public Dictionary<string, int> Lookup = new();

                    public BadDefaults(BadDefaults other)
                    {
                        Speed = 4.0f;
                        _count += 2;
                        _count++;
                        Lookup = new Dictionary<string, int>();
                        other.Speed = 9.0f;
                    }
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorConstructorWriteTest",
            new[] { tree },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out _,
            out var diagnostics);

        Diagnostic[] writes = diagnostics
            .Where(diagnostic => diagnostic.Id == "ACACIA007")
            .OrderBy(diagnostic => diagnostic.Location.SourceSpan.Start)
            .ToArray();
        Assert.Equal(3, writes.Length);
        Assert.Contains("Speed", writes[0].GetMessage());
        Assert.Contains("_count", writes[1].GetMessage());
        Assert.Contains("_count", writes[2].GetMessage());
        Assert.All(writes, diagnostic => Assert.Equal(DiagnosticSeverity.Error, diagnostic.Severity));
    }

    [Fact]
    public void BehaviourRegistrationGenerator_WovenString_SkipsSerializerButKeepsManifest()
    {
        // A serialized string is woven into a native-storage-backed property (its
        // value lives in DynamicScriptFields and survives an ALC hot-reload there),
        // so the generator must (a) keep its manifest entry as a dynamic scalar with
        // valueTag 13, (b) NOT emit the retired generated source, and (c) NOT persist
        // it through the managed serializer, which would fight the authoritative
        // native value on restore. The sibling Dictionary is also native-backed.
        const string userCode = """
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace MyGame
            {
                public partial class Greeter : AcaciaScript, IUpdate
                {
                    public string Message;
                    public Dictionary<string, int> Scores;
                    public void Update() {}
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorWovenStringTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);

        // (a) The ECS field manifest keeps the string as a dynamic scalar (kind 0)
        // with the dynamic-string value tag 13, so the weaver and native side learn
        // to weave and store it.
        GeneratedSourceResult manifest = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "GeneratedEcsFieldManifest.g.cs");
        // The manifest JSON is embedded as a verbatim C# literal (quotes doubled);
        // un-double them to assert against the plain JSON.
        string manifestJson = manifest.SourceText.ToString().Replace("\"\"", "\"");
        Assert.Contains(
            "\"name\":\"Message\",\"kind\":0,\"elementTag\":0,\"keyTag\":0,\"valueTag\":13",
            manifestJson);
        Assert.Contains(
            "\"name\":\"Scores\",\"kind\":3,\"elementTag\":0,\"keyTag\":13,\"valueTag\":1",
            manifestJson);

        // (b) The retired source is gone entirely.
        Assert.DoesNotContain(result.GeneratedSources, s => s.HintName == "Script" + "Sync.g.cs");

        // (c) Neither native-backed field is persisted by the managed serializer.
        GeneratedSourceResult serializer = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptSerializer.g.cs");
        string serializerSource = serializer.SourceText.ToString();
        Assert.DoesNotContain("Message", serializerSource);
        Assert.DoesNotContain("Scores", serializerSource);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_WovenArray_SkipsSerializerButKeepsManifest()
    {
        // A single-dimension array of a supported scalar element is woven into native
        // storage exactly like a string: its elements live in DynamicScriptFields and
        // are read/written element-wise through native accessors. The generator must
        // therefore (a) keep its manifest entry as a dynamic array (kind 1) carrying
        // its element tag and (b) NOT persist it through the
        // managed serializer, which would fight the authoritative native value on
        // restore. The sibling Dictionary is native-backed as well.
        const string userCode = """
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace MyGame
            {
                public partial class Waypoints : AcaciaScript, IUpdate
                {
                    public int[] Numbers;
                    public Dictionary<string, int> Scores;
                    public void Update() {}
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorWovenArrayTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);

        // (a) The ECS field manifest keeps the array as a dynamic array (kind 1) with
        // the int element tag (1), so the weaver and native side learn to weave and
        // store it.
        GeneratedSourceResult manifest = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "GeneratedEcsFieldManifest.g.cs");
        string manifestJson = manifest.SourceText.ToString().Replace("\"\"", "\"");
        Assert.Contains(
            "\"name\":\"Numbers\",\"kind\":1,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0",
            manifestJson);
        Assert.Contains("\"name\":\"Scores\"", manifestJson);

        // (b) Neither native-backed collection is managed-serialized.
        GeneratedSourceResult serializer = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptSerializer.g.cs");
        string serializerSource = serializer.SourceText.ToString();
        Assert.DoesNotContain("Numbers", serializerSource);
        Assert.DoesNotContain("Scores", serializerSource);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_WovenList_SkipsSerializerButKeepsManifest()
    {
        // A List<T> of a supported scalar element is woven into native storage exactly
        // like a single-dimension array: its elements live in DynamicScriptFields and
        // are read/written element-wise through the live AcaciaScriptList<T> view. The
        // generator must therefore (a) keep its manifest entry as a dynamic list
        // (kind 2) carrying its element tag and (b) NOT persist it
        // through the managed serializer, which would fight the authoritative native
        // value on restore. The sibling Dictionary is native-backed as well.
        const string userCode = """
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace MyGame
            {
                public partial class Waypoints : AcaciaScript, IUpdate
                {
                    public List<int> Numbers;
                    public Dictionary<string, int> Scores;
                    public void Update() {}
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorWovenListTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);

        // (a) The ECS field manifest keeps the list as a dynamic list (kind 2) with the
        // int element tag (1), so the weaver and native side learn to weave and store it.
        GeneratedSourceResult manifest = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "GeneratedEcsFieldManifest.g.cs");
        string manifestJson = manifest.SourceText.ToString().Replace("\"\"", "\"");
        Assert.Contains(
            "\"name\":\"Numbers\",\"kind\":2,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0",
            manifestJson);
        Assert.Contains("\"name\":\"Scores\"", manifestJson);

        // (b) Neither native-backed collection is managed-serialized.
        GeneratedSourceResult serializer = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptSerializer.g.cs");
        string serializerSource = serializer.SourceText.ToString();
        Assert.DoesNotContain("Numbers", serializerSource);
        Assert.DoesNotContain("Scores", serializerSource);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_WovenDictionaryAndHashSet_EmitCanonicalMetadataAndDefaults()
    {
        const string userCode = """
            #nullable enable
            using System;
            using System.Collections.Generic;
            using System.Numerics;
            using Acacia.Engine;

            namespace MyGame
            {
                public enum Mode : ushort
                {
                    First = 1,
                    Second = 2,
                }

                public abstract partial class OtherScript : AcaciaScript
                {
                }

                public partial class NativeCollections : AcaciaScript
                {
                    public Dictionary<string, int>? NullDictionary;
                    public Dictionary<string, int>? DefaultDictionary = default;
                    public Dictionary<string, int> EmptyDictionary = new();
                    [SerializeField] private Dictionary<string, int> _scores = new()
                    {
                        { "beta", 2 },
                        { "alpha", 1 },
                    };
                    public Dictionary<int, Node?> Nodes = new() { { 7, null } };
                    public Dictionary<string, Camera3D?> Cameras = new() { { "main", null } };
                    public Dictionary<string, int> OrdinalDictionary = new(StringComparer.Ordinal)
                    {
                        { "key", 4 },
                    };
                    public Dictionary<string, int> NullComparerDictionary = new(comparer: null)
                    {
                        { "key", 5 },
                    };
                    public Dictionary<string, int> IndexOverwrite = new()
                    {
                        ["key"] = 1,
                        ["key"] = 2,
                    };
                    public HashSet<int>? NullSet;
                    public HashSet<int>? DefaultSet = default;
                    public HashSet<int> EmptySet = new();
                    public HashSet<int> DeduplicatedSet = new() { 3, 3, 2 };
                    [SerializeField] private HashSet<Mode> _modes = new() { Mode.Second, Mode.First };
                    public HashSet<OtherScript?> Scripts = new() { null };
                    public HashSet<string> DefaultComparerSet = new(EqualityComparer<string>.Default)
                    {
                        "value",
                    };
                    public HashSet<int> DefaultLiteralComparerSet = new(comparer: default)
                    {
                        6,
                    };
                    public Vector2[] Points = { new Vector2(1.0f, 2.0f) };
                    public List<Vector3> Path = new()
                    {
                        new Vector3(3.0f, 4.0f, 5.0f),
                    };
                    public Dictionary<Vector4, Quaternion> Rotations = new()
                    {
                        [new Vector4(1.0f, 2.0f, 3.0f, 4.0f)] = Quaternion.Identity,
                    };
                    public Dictionary<Vector2, int> SignedZeroIndexOverwrite = new()
                    {
                        [new Vector2(-0.0f, 1.0f)] = 1,
                        [new Vector2(+0.0f, 1.0f)] = 2,
                    };
                    public HashSet<Quaternion> Orientations = new()
                    {
                        Quaternion.Identity,
                    };
                    public HashSet<Vector2> SignedZeroSet = new()
                    {
                        new Vector2(-0.0f, 1.0f),
                        new Vector2(+0.0f, 1.0f),
                    };
                    public List<Vector3> OverloadPath = new()
                    {
                        new Vector3(new Vector2(1.0f, 2.0f), 3.0f),
                    };
                    public Vector4[] OverloadVectors =
                    {
                        new Vector4(new Vector3(1.0f, 2.0f, 3.0f), 4.0f),
                        new Vector4(new Vector2(5.0f, 6.0f), 7.0f, 8.0f),
                    };
                    public List<Quaternion> OverloadQuaternions = new()
                    {
                        new Quaternion(new Vector3(1.0f, 2.0f, 3.0f), 4.0f),
                    };
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorNativeHashCollectionsTest",
            new[] { tree },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation outputCompilation,
            out var diagnostics);

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(
            outputCompilation.GetDiagnostics(),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        string ecsManifestSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        string ecsManifest = ExtractGeneratedConstString(ecsManifestSource, "Json");
        Assert.Contains(
            "\"name\":\"NullDictionary\",\"kind\":3,\"elementTag\":0,\"keyTag\":13,\"valueTag\":1,\"replicated\":false,\"predict\":false,\"hasInitializer\":false,\"defaultValue\":null",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"DefaultDictionary\",\"kind\":3,\"elementTag\":0,\"keyTag\":13,\"valueTag\":1,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":null",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"EmptyDictionary\",\"kind\":3,\"elementTag\":0,\"keyTag\":13,\"valueTag\":1,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[]",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"_scores\",\"kind\":3,\"elementTag\":0,\"keyTag\":13,\"valueTag\":1,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[[\"beta\",2],[\"alpha\",1]]",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"Nodes\",\"kind\":3,\"elementTag\":0,\"keyTag\":1,\"valueTag\":18",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"Cameras\",\"kind\":3,\"elementTag\":0,\"keyTag\":13,\"valueTag\":18",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"OrdinalDictionary\",\"kind\":3,\"elementTag\":0,\"keyTag\":13,\"valueTag\":1,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[[\"key\",4]]",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"NullComparerDictionary\",\"kind\":3,\"elementTag\":0,\"keyTag\":13,\"valueTag\":1,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[[\"key\",5]]",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"IndexOverwrite\",\"kind\":3,\"elementTag\":0,\"keyTag\":13,\"valueTag\":1,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[[\"key\",2]]",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"NullSet\",\"kind\":4,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\"predict\":false,\"hasInitializer\":false,\"defaultValue\":null",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"DefaultSet\",\"kind\":4,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":null",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"EmptySet\",\"kind\":4,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[]",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"DeduplicatedSet\",\"kind\":4,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[3,2]",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"_modes\",\"kind\":4,\"elementTag\":15,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[2,1]",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"Scripts\",\"kind\":4,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"DefaultComparerSet\",\"kind\":4,\"elementTag\":13,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[\"value\"]",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"DefaultLiteralComparerSet\",\"kind\":4,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\"predict\":false,\"hasInitializer\":true,\"defaultValue\":[6]",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"Points\",\"kind\":1,\"elementTag\":8,\"keyTag\":0,\"valueTag\":0",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"Path\",\"kind\":2,\"elementTag\":9,\"keyTag\":0,\"valueTag\":0",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"Rotations\",\"kind\":3,\"elementTag\":0,\"keyTag\":10,\"valueTag\":11",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"SignedZeroIndexOverwrite\",\"kind\":3,\"elementTag\":0,\"keyTag\":8,\"valueTag\":1",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"Orientations\",\"kind\":4,\"elementTag\":11,\"keyTag\":0,\"valueTag\":0",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"SignedZeroSet\",\"kind\":4,\"elementTag\":8,\"keyTag\":0,\"valueTag\":0",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"OverloadPath\",\"kind\":2,\"elementTag\":9,\"keyTag\":0,\"valueTag\":0",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"OverloadVectors\",\"kind\":1,\"elementTag\":10,\"keyTag\":0,\"valueTag\":0",
            ecsManifest);
        Assert.Contains(
            "\"name\":\"OverloadQuaternions\",\"kind\":2,\"elementTag\":11,\"keyTag\":0,\"valueTag\":0",
            ecsManifest);

        using var ecsDocument = JsonDocument.Parse(ecsManifest);
        JsonElement ecsType = Assert.Single(
            ecsDocument.RootElement.GetProperty("types").EnumerateArray());
        Dictionary<string, JsonElement> dynamicFields = ecsType
            .GetProperty("dynamicFields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);
        Assert.Equal(2, dynamicFields["Points"].GetProperty("defaultValue")[0].GetArrayLength());
        Assert.Equal(3, dynamicFields["Path"].GetProperty("defaultValue")[0].GetArrayLength());
        Assert.Equal(4, dynamicFields["Rotations"].GetProperty("defaultValue")[0][0].GetArrayLength());
        Assert.Equal(4, dynamicFields["Rotations"].GetProperty("defaultValue")[0][1].GetArrayLength());
        JsonElement signedZeroPair = Assert.Single(
            dynamicFields["SignedZeroIndexOverwrite"].GetProperty("defaultValue").EnumerateArray());
        Assert.Equal(2, signedZeroPair[1].GetInt32());
        Assert.Single(dynamicFields["SignedZeroSet"].GetProperty("defaultValue").EnumerateArray());
        Assert.Equal(
            new[] { 1.0f, 2.0f, 3.0f },
            dynamicFields["OverloadPath"].GetProperty("defaultValue")[0]
                .EnumerateArray()
                .Select(component => component.GetSingle()));
        Assert.Equal(
            new[] { 1.0f, 2.0f, 3.0f, 4.0f },
            dynamicFields["OverloadVectors"].GetProperty("defaultValue")[0]
                .EnumerateArray()
                .Select(component => component.GetSingle()));
        Assert.Equal(
            new[] { 5.0f, 6.0f, 7.0f, 8.0f },
            dynamicFields["OverloadVectors"].GetProperty("defaultValue")[1]
                .EnumerateArray()
                .Select(component => component.GetSingle()));
        Assert.Equal(
            new[] { 1.0f, 2.0f, 3.0f, 4.0f },
            dynamicFields["OverloadQuaternions"].GetProperty("defaultValue")[0]
                .EnumerateArray()
                .Select(component => component.GetSingle()));

        string serializerSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "ScriptSerializer.g.cs")
            .SourceText.ToString();
        string accessorSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "ScriptFieldAccessors.g.cs")
            .SourceText.ToString();
        foreach (string fieldName in new[] { "_scores", "_modes", "Nodes", "Cameras", "Scripts" })
        {
            Assert.DoesNotContain(fieldName, serializerSource);
            Assert.DoesNotContain(fieldName, accessorSource);
        }

        string descriptorSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "GeneratedDescriptorManifest.g.cs")
            .SourceText.ToString();
        using var descriptorDocument = JsonDocument.Parse(
            ExtractGeneratedVerbatimString(descriptorSource, "DescriptorManifestJson"));
        JsonElement descriptorComponent = Assert.Single(
            descriptorDocument.RootElement.GetProperty("components").EnumerateArray(),
            component => component.GetProperty("name").GetString() == "NativeCollections");
        Dictionary<string, JsonElement> descriptorFields = descriptorComponent
            .GetProperty("fields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);

        JsonElement scoreType = descriptorFields["_scores"].GetProperty("ty");
        Assert.Equal("array", scoreType.GetProperty("kind").GetString());
        JsonElement pairType = scoreType.GetProperty("element");
        Assert.Equal("table", pairType.GetProperty("kind").GetString());
        Assert.Equal(
            new[] { "Key", "Value" },
            pairType.GetProperty("fields").EnumerateArray()
                .Select(field => field.GetProperty("name").GetString()));
        Assert.Equal(
            new[] { "beta", "alpha" },
            descriptorFields["_scores"].GetProperty("defaultValue").EnumerateArray()
                .Select(pair => pair.GetProperty("Key").GetString()));
        JsonElement indexPair = Assert.Single(
            descriptorFields["IndexOverwrite"].GetProperty("defaultValue").EnumerateArray());
        Assert.Equal(2, indexPair.GetProperty("Value").GetInt32());
        Assert.Equal(
            new[] { 3, 2 },
            descriptorFields["DeduplicatedSet"].GetProperty("defaultValue")
                .EnumerateArray()
                .Select(value => value.GetInt32()));
        Assert.Equal(
            new[] { "First", "Second" },
            descriptorFields["_modes"].GetProperty("ty").GetProperty("element")
                .GetProperty("variants")
                .EnumerateArray()
                .Select(value => value.GetString()));

        JsonElement cameraValueType = descriptorFields["Cameras"]
            .GetProperty("ty")
            .GetProperty("element")
            .GetProperty("fields")[1]
            .GetProperty("ty");
        Assert.Equal("componentRef", cameraValueType.GetProperty("kind").GetString());
        Assert.Equal(
            "acacia.render3d.Camera3D",
            cameraValueType.GetProperty("component_type").GetProperty("key").GetString());

        JsonElement scriptElementType = descriptorFields["Scripts"]
            .GetProperty("ty")
            .GetProperty("element");
        Assert.Equal("componentRef", scriptElementType.GetProperty("kind").GetString());
        Assert.Equal(
            "script://GameAssembly/MyGame.OtherScript",
            scriptElementType.GetProperty("component_type").GetProperty("key").GetString());
    }

    [Fact]
    public void BehaviourRegistrationGenerator_RejectsUnsupportedHashCollectionsAndComparers()
    {
        const string userCode = """
            using System;
            using System.Collections.Generic;
            using System.Numerics;
            using Acacia.Engine;

            namespace MyGame
            {
                public partial class InvalidCollections : AcaciaScript
                {
                    public Dictionary<Node, int> InvalidReferenceKeys = new();
                    public Dictionary<Color, int> InvalidColorKeys = new();
                    public Dictionary<int, Color> InvalidColorValues = new();
                    public HashSet<Color> InvalidColorElements = new();
                    public Dictionary<string, int> CustomDictionary = new(StringComparer.OrdinalIgnoreCase);
                    public HashSet<string> CustomSet = new(StringComparer.OrdinalIgnoreCase);
                    public Dictionary<string, int> NegativeDictionary = new(-1);
                    public HashSet<int> NegativeSet = new(-1);
                    public Dictionary<string, int> DuplicateAdd = new()
                    {
                        { "same", 1 },
                        { "same", 2 },
                    };
                    public Dictionary<Vector2, int> SignedZeroDuplicateAdd = new()
                    {
                        { new Vector2(-0.0f, 1.0f), 1 },
                        { new Vector2(+0.0f, 1.0f), 2 },
                    };
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorInvalidHashCollectionsTest",
            new[] { tree },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out var diagnostics);

        Diagnostic[] unsupportedTypes = diagnostics
            .Where(diagnostic => diagnostic.Id == "ACACIA002")
            .ToArray();
        Assert.Equal(4, unsupportedTypes.Length);
        Assert.Contains(unsupportedTypes, diagnostic => diagnostic.GetMessage().Contains("InvalidReferenceKeys"));
        Assert.Contains(unsupportedTypes, diagnostic => diagnostic.GetMessage().Contains("InvalidColorKeys"));
        Assert.Contains(unsupportedTypes, diagnostic => diagnostic.GetMessage().Contains("InvalidColorValues"));
        Assert.Contains(unsupportedTypes, diagnostic => diagnostic.GetMessage().Contains("InvalidColorElements"));

        Diagnostic[] unsupportedInitializers = diagnostics
            .Where(diagnostic => diagnostic.Id == "ACACIA008")
            .ToArray();
        Assert.Equal(6, unsupportedInitializers.Length);
        Assert.Contains(unsupportedInitializers, diagnostic => diagnostic.GetMessage().Contains("CustomDictionary"));
        Assert.Contains(unsupportedInitializers, diagnostic => diagnostic.GetMessage().Contains("CustomSet"));
        Assert.Contains(unsupportedInitializers, diagnostic => diagnostic.GetMessage().Contains("NegativeDictionary"));
        Assert.Contains(unsupportedInitializers, diagnostic => diagnostic.GetMessage().Contains("NegativeSet"));
        Assert.Contains(unsupportedInitializers, diagnostic => diagnostic.GetMessage().Contains("DuplicateAdd"));
        Assert.Contains(unsupportedInitializers, diagnostic => diagnostic.GetMessage().Contains("SignedZeroDuplicateAdd"));
        Assert.All(
            unsupportedTypes.Concat(unsupportedInitializers),
            diagnostic => Assert.Equal(DiagnosticSeverity.Error, diagnostic.Severity));
    }

    [Fact]
    public void BehaviourRegistrationGenerator_WovenRefElementArrays_KeepManifestTagsAndSkipSerializer()
    {
        // An array whose element is an AssetRef<T> (tag 17), a Node, or a Component
        // (tag 18) is a reference-element collection: each element is a 16-byte GUID
        // stored in DynamicScriptFields and resolved per access through the woven
        // accessors, exactly like a fixed reference field. The generator must (a) keep
        // each manifest entry as a dynamic array (kind 1) carrying the reference element
        // tag and does not serialize them -- native storage is authoritative.
        const string userCode = """
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace MyGame
            {
                public partial class RefWaypoints : AcaciaScript, IUpdate
                {
                    public AssetRef<NodeAsset>[] Assets;
                    public Node[] Nodes;
                    public Camera3D[] Cameras;
                    public Dictionary<string, int> Scores;
                    public void Update() {}
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorWovenRefArrayTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);

        GeneratedSourceResult manifest = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "GeneratedEcsFieldManifest.g.cs");
        string manifestJson = manifest.SourceText.ToString().Replace("\"\"", "\"");
        Assert.Contains(
            "\"name\":\"Assets\",\"kind\":1,\"elementTag\":17,\"keyTag\":0,\"valueTag\":0",
            manifestJson);
        Assert.Contains(
            "\"name\":\"Nodes\",\"kind\":1,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0",
            manifestJson);
        Assert.Contains(
            "\"name\":\"Cameras\",\"kind\":1,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0",
            manifestJson);
        Assert.Contains("\"name\":\"Scores\"", manifestJson);

        GeneratedSourceResult serializer = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptSerializer.g.cs");
        string serializerSource = serializer.SourceText.ToString();
        Assert.DoesNotContain("Assets", serializerSource);
        Assert.DoesNotContain("Nodes", serializerSource);
        Assert.DoesNotContain("Cameras", serializerSource);
        Assert.DoesNotContain("Scores", serializerSource);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_WovenRefElementLists_KeepManifestTagsAndSkipSerializer()
    {
        // The List<T> counterpart of the reference-element array case: a
        // List<AssetRef<T>> (tag 17), List<Node>, or List<Component> (tag 18) is a woven
        // reference-element collection. The generator keeps each manifest entry as a
        // dynamic list (kind 2) carrying the reference element tag, and skips
        // serialization.
        const string userCode = """
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace MyGame
            {
                public partial class RefWaypoints : AcaciaScript, IUpdate
                {
                    public List<AssetRef<NodeAsset>> Assets;
                    public List<Node> Nodes;
                    public List<Camera3D> Cameras;
                    public Dictionary<string, int> Scores;
                    public void Update() {}
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorWovenRefListTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);

        GeneratedSourceResult manifest = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "GeneratedEcsFieldManifest.g.cs");
        string manifestJson = manifest.SourceText.ToString().Replace("\"\"", "\"");
        Assert.Contains(
            "\"name\":\"Assets\",\"kind\":2,\"elementTag\":17,\"keyTag\":0,\"valueTag\":0",
            manifestJson);
        Assert.Contains(
            "\"name\":\"Nodes\",\"kind\":2,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0",
            manifestJson);
        Assert.Contains(
            "\"name\":\"Cameras\",\"kind\":2,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0",
            manifestJson);
        Assert.Contains("\"name\":\"Scores\"", manifestJson);

        GeneratedSourceResult serializer = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptSerializer.g.cs");
        string serializerSource = serializer.SourceText.ToString();
        Assert.DoesNotContain("Assets", serializerSource);
        Assert.DoesNotContain("Nodes", serializerSource);
        Assert.DoesNotContain("Cameras", serializerSource);
        Assert.DoesNotContain("Scores", serializerSource);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_RequiresExactEngineAndSystemIdentities()
    {
        const string userCode = """
            using System;
            using Acacia.Engine;

            namespace Acacia.Engine
            {
                [AttributeUsage(AttributeTargets.Class)]
                public sealed class ExecutionOrderAttribute : Attribute
                {
                    public ExecutionOrderAttribute(int order) { }
                }

                [AttributeUsage(AttributeTargets.Class, AllowMultiple = true)]
                public sealed class RequireComponentAttribute : Attribute
                {
                    public RequireComponentAttribute(Type componentType) { }
                }

                [AttributeUsage(AttributeTargets.Class | AttributeTargets.Field, AllowMultiple = true)]
                public sealed class RenamedFromAttribute : Attribute
                {
                    public RenamedFromAttribute(string name) { }
                }

                [AttributeUsage(AttributeTargets.Field)]
                public sealed class SerializeFieldAttribute : Attribute { }

                [AttributeUsage(AttributeTargets.Field)]
                public sealed class ReferenceAttribute : Attribute { }

                [AttributeUsage(AttributeTargets.Field)]
                public sealed class RangeAttribute : Attribute
                {
                    public RangeAttribute(float min, float max) { }
                }

                [AttributeUsage(AttributeTargets.Class)]
                public sealed class AssetCatalogTypeAttribute : Attribute
                {
                    public AssetCatalogTypeAttribute(string key) { }
                }
            }

            namespace Spoof
            {
                [AttributeUsage(AttributeTargets.Field)]
                public sealed class NonSerializedAttribute : Attribute { }

                public interface IUpdate
                {
                    void Update();
                }

                public abstract class AcaciaScript : global::Acacia.Engine.AcaciaScript
                {
                    public int Inherited;
                }
            }

            namespace Game
            {
                public interface IContract { }

                [Serializable]
                public sealed class Contract : IContract { }

                [AssetCatalogType("spoof-catalog")]
                public sealed class CatalogAsset : Asset { }

                [ExecutionOrder(99)]
                [RequireComponent(typeof(Transform3D))]
                [RenamedFrom("Game.LegacyIdentityScript")]
                public partial class IdentityScript : Spoof.AcaciaScript, Spoof.IUpdate
                {
                    [SerializeField] private int Hidden;
                    [Spoof.NonSerialized] public int Kept;
                    [Range(1, 2)] public int Ranged;
                    [Reference] private IContract? Contract;
                    public AssetRef<CatalogAsset> Catalog;

                    public void Update() { }
                }

                public partial class ExactCallbackScript : global::Acacia.Engine.AcaciaScript,
                    global::Acacia.Engine.IUpdate
                {
                    public void Update() { }
                }
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out Compilation outputCompilation,
            out ImmutableArray<Diagnostic> diagnostics);

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(
            outputCompilation.GetDiagnostics(),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);

        string behaviorSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "GeneratedBehaviorManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument behaviorDocument = JsonDocument.Parse(
            ExtractGeneratedConstString(behaviorSource, "Json"));
        Dictionary<string, JsonElement> behaviors = behaviorDocument.RootElement
            .GetProperty("behaviors")
            .EnumerateArray()
            .ToDictionary(item => item.GetProperty("fullName").GetString()!);
        Assert.Equal(0, behaviors["Game.IdentityScript"].GetProperty("callbackMask").GetByte());
        Assert.Equal(4, behaviors["Game.ExactCallbackScript"].GetProperty("callbackMask").GetByte());

        string ecsSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument ecsDocument = JsonDocument.Parse(
            ExtractGeneratedConstString(ecsSource, "Json"));
        JsonElement identityType = Assert.Single(
            ecsDocument.RootElement.GetProperty("types").EnumerateArray(),
            item => item.GetProperty("fullName").GetString() == "Game.IdentityScript");
        Assert.Empty(identityType.GetProperty("typeAliases").EnumerateArray());
        string[] fixedNames = identityType.GetProperty("fixedFields")
            .EnumerateArray()
            .Select(field => field.GetProperty("name").GetString()!)
            .ToArray();
        Assert.Contains("Inherited", fixedNames);
        Assert.Contains("Kept", fixedNames);
        Assert.Contains("Ranged", fixedNames);
        Assert.DoesNotContain("Hidden", fixedNames);
        Assert.Empty(ecsDocument.RootElement.GetProperty("referenceTypes").EnumerateArray());

        ulong identityTypeId = XxHash64.Hash(Encoding.UTF8.GetBytes("Game.IdentityScript"));
        string registrationSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "ScriptRegistration.g.cs")
            .SourceText.ToString();
        Assert.DoesNotContain(
            $"SetScriptExecutionOrder(0x{identityTypeId:X16}UL",
            registrationSource,
            StringComparison.Ordinal);
        Assert.DoesNotContain(
            $"SetScriptRequiredComponents(0x{identityTypeId:X16}UL",
            registrationSource,
            StringComparison.Ordinal);

        string fieldMetadataSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "FieldMetadata.g.cs")
            .SourceText.ToString();
        Assert.DoesNotContain("new FieldAttributeInfo(\"Range\"", fieldMetadataSource, StringComparison.Ordinal);

        string descriptorSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "GeneratedDescriptorManifest.g.cs")
            .SourceText.ToString();
        Assert.DoesNotContain("spoof-catalog", descriptorSource, StringComparison.Ordinal);
    }

    [Fact]
    public void DataAssetGenerator_RequiresExactEngineIdentities()
    {
        const string spoofedCode = """
            using System;

            namespace Acacia.Engine
            {
                [AttributeUsage(AttributeTargets.Field)]
                public sealed class SerializeFieldAttribute : Attribute { }

                [AttributeUsage(AttributeTargets.Class)]
                public sealed class ProjectSettingsAttribute : Attribute
                {
                    public ProjectSettingsAttribute(string name) { }
                }
            }

            namespace FalseBase
            {
                public class AcaciaData { }
            }

            namespace Spoof
            {
                public abstract class AcaciaData : global::Acacia.Engine.AcaciaData
                {
                    public int Inherited;
                }
            }

            namespace Game
            {
                public sealed class Ignored : FalseBase.AcaciaData
                {
                    public int Value;
                }

                [global::Acacia.Engine.ProjectSettings("spoof-settings")]
                public sealed class Imported : Spoof.AcaciaData
                {
                    [global::Acacia.Engine.SerializeField] internal int Hidden;
                    public int Visible;
                }
            }
            """;

        GeneratorRunResult spoofedResult = RunDataAssetGenerator(
            spoofedCode,
            out Compilation spoofedOutput,
            out ImmutableArray<Diagnostic> spoofedDiagnostics);
        Assert.DoesNotContain(
            spoofedDiagnostics,
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(
            spoofedOutput.GetDiagnostics(),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);

        string spoofedManifestSource = Assert.Single(
                spoofedResult.GeneratedSources,
                source => source.HintName == "DataAssetManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument spoofedDocument = JsonDocument.Parse(
            ExtractGeneratedConstString(spoofedManifestSource, "Json"));
        JsonElement type = Assert.Single(spoofedDocument.RootElement.GetProperty("types").EnumerateArray());
        Assert.Equal("Game.Imported", type.GetProperty("fullName").GetString());
        string[] fieldNames = type.GetProperty("fields")
            .EnumerateArray()
            .Select(field => field.GetProperty("name").GetString()!)
            .ToArray();
        Assert.Contains("Inherited", fieldNames);
        Assert.Contains("Visible", fieldNames);
        Assert.DoesNotContain("Hidden", fieldNames);

        string spoofedRegistration = Assert.Single(
                spoofedResult.GeneratedSources,
                source => source.HintName == "DataRegistration.g.cs")
            .SourceText.ToString();
        Assert.DoesNotContain("spoof-settings", spoofedRegistration, StringComparison.Ordinal);

        const string exactCode = """
            using Acacia.Engine;

            namespace Game;

            [ProjectSettings("exact-settings")]
            public sealed class ExactData : AcaciaData
            {
                [SerializeField] internal int Internal;
                public int Public;
            }
            """;
        GeneratorRunResult exactResult = RunDataAssetGenerator(
            exactCode,
            out Compilation exactOutput,
            out ImmutableArray<Diagnostic> exactDiagnostics);
        Assert.DoesNotContain(
            exactDiagnostics,
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(
            exactOutput.GetDiagnostics(),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        string exactRegistration = Assert.Single(
                exactResult.GeneratedSources,
                source => source.HintName == "DataRegistration.g.cs")
            .SourceText.ToString();
        Assert.Contains("exact-settings", exactRegistration, StringComparison.Ordinal);
        Assert.Contains("Internal", exactRegistration, StringComparison.Ordinal);
        Assert.Contains("Public", exactRegistration, StringComparison.Ordinal);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_EmitsBehaviorManifest_ForAllConcreteScripts()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame
            {
                public class Player : AcaciaScript { }
                public class Mover2D : AcaciaScript2D { }
                public class Mover3D : AcaciaScript3D { }
                public sealed class Enemy : AcaciaScript, IUpdate
                {
                    public void Update() {}
                }
                public abstract class BaseBrain : AcaciaScript { }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorBehaviorManifestTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult manifest = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "GeneratedBehaviorManifest.g.cs");
        string source = manifest.SourceText.ToString();

        Assert.Contains("\"\"schemaVersion\"\":1", source);
        Assert.Contains("\"\"fullName\"\":\"\"MyGame.Player\"\"", source);
        Assert.Contains("\"\"name\"\":\"\"Player\"\"", source);
        Assert.Contains("\"\"dimension\"\":\"\"general\"\"", source);
        Assert.Contains("\"\"fullName\"\":\"\"MyGame.Mover2D\"\"", source);
        Assert.Contains("\"\"dimension\"\":\"\"2d\"\"", source);
        Assert.Contains("\"\"fullName\"\":\"\"MyGame.Mover3D\"\"", source);
        Assert.Contains("\"\"dimension\"\":\"\"3d\"\"", source);
        Assert.Contains("\"\"fullName\"\":\"\"MyGame.Enemy\"\"", source);
        Assert.Contains("\"\"name\"\":\"\"Enemy\"\"", source);
        Assert.DoesNotContain("BaseBrain", source);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_RegistersSealedRuntimeScriptsByWorldName()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame
            {
                public sealed class Player : AcaciaScript, IUpdate
                {
                    public void Update() {}
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorRuntimeNameTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult registration = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptRegistration.g.cs");
        GeneratedSourceResult factory = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptFactory.g.cs");

        string registrationSource = registration.SourceText.ToString();
        string factorySource = factory.SourceText.ToString();

        Assert.Contains("ScriptRuntime.RegisterManagedScriptFactory<global::MyGame.Player>", registrationSource);
        Assert.Contains(", \"MyGame.Player\",", registrationSource);
        Assert.DoesNotContain(", \"Player\",", registrationSource);
        Assert.Contains("case \"MyGame.Player\":", factorySource);
        Assert.DoesNotContain("case \"Player\":", factorySource);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_RequireComponent_UsesNativeDescriptorKeysForRenamedWrappers()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame
            {
                [RequireComponent(typeof(ParticleSystem3D))]
                [RequireComponent(typeof(NavMeshAgent3D))]
                [RequireComponent(typeof(NavMeshSurface3D))]
                [RequireComponent(typeof(NavMeshObstacle3D))]
                [RequireComponent(typeof(BoxCollider3D))]
                [RequireComponent(typeof(CircleCollider2D))]
                [RequireComponent(typeof(SkinnedMeshRenderer3D))]
                [RequireComponent(typeof(Decal3D))]
                [RequireComponent(typeof(ParticleSystem2D))]
                [RequireComponent(typeof(ParticleSystemRenderer3D))]
                public sealed partial class RequiresNativeWrappers : AcaciaScript
                {
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorRequireComponentTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        string source = string.Join(
            "\n",
            result.GeneratedSources.Select(generated => generated.SourceText.ToString()));

        Assert.Contains("acacia.particles3d.ParticleSystem3D", source);
        Assert.Contains("acacia.navigation3d.NavMeshAgent", source);
        Assert.Contains("acacia.navigation3d.NavMeshSurface", source);
        Assert.Contains("acacia.navigation3d.NavMeshObstacle", source);
        Assert.Contains("acacia.physics3d.Collider3D", source);
        Assert.Contains("acacia.physics2d.Collider2D", source);
        Assert.Contains("acacia.render3d.SkinnedMeshRenderer3D", source);
        Assert.Contains("acacia.render3d.Decal3D", source);
        Assert.Contains("acacia.particles2d.ParticleSystem2D", source);
        Assert.DoesNotContain("acacia.render3d.ParticleSystem3D", source);
        Assert.DoesNotContain("acacia.component.ParticleSystemRenderer3D", source);
        Assert.DoesNotContain("acacia.component.NavMeshAgent3D", source);
        Assert.DoesNotContain("acacia.component.NavMeshSurface3D", source);
        Assert.DoesNotContain("acacia.component.NavMeshObstacle3D", source);
        Assert.DoesNotContain("acacia.component.BoxCollider3D", source);
        Assert.DoesNotContain("acacia.component.CircleCollider2D", source);
        Assert.DoesNotContain("acacia.component.SkinnedMeshRenderer3D", source);
        Assert.DoesNotContain("acacia.component.Decal3D", source);
        Assert.DoesNotContain("acacia.component.ParticleSystem2D", source);
    }

    [Fact]
    public void RequireComponent_CustomNamesMatchingInternalDescriptors_AreNotSpecialMapped()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame
            {
                public sealed class LocalTransform3D : Component {}
                public sealed class LocalTransform2D : Component {}
                public sealed class GlobalTransform3D : Component {}
                public sealed class Layers : Component {}
                public sealed class Parent : Component {}
                public sealed class Children : Component {}
                public sealed class Name : Component {}
                public sealed class GameTag : Component {}
                public sealed class Disabled : Component {}
                public sealed class DisabledByParent : Component {}
                public sealed class ParticleEmitter : Component {}
                public sealed class ParticleEmitter2D : Component {}
                public sealed class SpriteRenderer : Component {}
                public sealed class Tilemap : Component {}
                public sealed class ColliderProps : Component {}
                public sealed class ColliderProps2D : Component {}
                public sealed class NavMeshAgent : Component {}
                public sealed class NavMeshSurface : Component {}
                public sealed class NavMeshObstacle : Component {}

                [RequireComponent(typeof(LocalTransform3D))]
                [RequireComponent(typeof(LocalTransform2D))]
                [RequireComponent(typeof(GlobalTransform3D))]
                [RequireComponent(typeof(Layers))]
                [RequireComponent(typeof(Parent))]
                [RequireComponent(typeof(Children))]
                [RequireComponent(typeof(Name))]
                [RequireComponent(typeof(GameTag))]
                [RequireComponent(typeof(Disabled))]
                [RequireComponent(typeof(DisabledByParent))]
                [RequireComponent(typeof(ParticleEmitter))]
                [RequireComponent(typeof(ParticleEmitter2D))]
                [RequireComponent(typeof(SpriteRenderer))]
                [RequireComponent(typeof(Tilemap))]
                [RequireComponent(typeof(ColliderProps))]
                [RequireComponent(typeof(ColliderProps2D))]
                [RequireComponent(typeof(NavMeshAgent))]
                [RequireComponent(typeof(NavMeshSurface))]
                [RequireComponent(typeof(NavMeshObstacle))]
                public sealed partial class RequiresCustomNames : AcaciaScript
                {
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorRequireComponentCustomNamesTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        string source = string.Join(
            "\n",
            result.GeneratedSources.Select(generated => generated.SourceText.ToString()));

        string[] customNames =
        {
            "LocalTransform3D",
            "LocalTransform2D",
            "GlobalTransform3D",
            "Layers",
            "Parent",
            "Children",
            "Name",
            "GameTag",
            "Disabled",
            "DisabledByParent",
            "ParticleEmitter",
            "ParticleEmitter2D",
            "SpriteRenderer",
            "Tilemap",
            "ColliderProps",
            "ColliderProps2D",
            "NavMeshAgent",
            "NavMeshSurface",
            "NavMeshObstacle",
        };

        foreach (string name in customNames)
            Assert.Contains($"acacia.component.{name}", source);

        string[] removedMappings =
        {
            "acacia.core.GlobalTransform3D",
            "acacia.core.Layers",
            "acacia.core.Parent",
            "acacia.core.Children",
            "acacia.core.Name",
            "acacia.core.GameTag",
            "acacia.core.Disabled",
            "acacia.core.DisabledByParent",
            "acacia.render2d.Tilemap",
            "acacia.physics3d.ColliderProps",
            "acacia.physics2d.ColliderProps2D",
        };

        foreach (string mapping in removedMappings)
            Assert.DoesNotContain(mapping, source);
    }

    [Fact]
    public void PersistenceGenerator_EmitsDirectCodecsWithoutRuntimeReflection()
    {
        const string userCode = """
            using Acacia.Engine.Persistence;

            namespace MyGame
            {
                [Options]
                public partial class GameOptions
                {
                    public float MasterVolume { get; set; } = 1.0f;
                    public int QualityLevel { get; set; } = 2;
                }

                [System.Serializable]
                public class PlayerStats
                {
                    public int Health { get; set; } = 100;
                    public double Xp { get; set; }
                }

                public class PlayerSave
                {
                    public string CurrentLevel { get; set; } = "";
                    public int[] UnlockedAchievements { get; set; } = System.Array.Empty<int>();
                    public System.Collections.Generic.List<int> Scores { get; set; } = new();
                    public PlayerStats Stats { get; set; } = new PlayerStats();
                }

                public static class Boot
                {
                    public static void Register()
                    {
                        SaveSystem.Register<PlayerSave>(2);
                        SaveSystem.Write(0, new PlayerSave());
                        _ = SaveSystem.Read<PlayerSave>(0);
                        _ = SaveSystem.ReadOrDefault<PlayerSave>(0);
                    }
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "PersistenceGeneratorTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(new PersistenceGenerator());
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult generated = Assert.Single(result.GeneratedSources);
        string source = generated.SourceText.ToString();

        Assert.Contains("PersistenceRegistry.RegisterOptions<global::MyGame.GameOptions>", source);
        Assert.Contains("PersistenceRegistry.RegisterSave<global::MyGame.PlayerSave>", source);
        Assert.Contains("new PersistenceTypeSchema(", source);
        Assert.Contains("PersistenceFieldKind.Float32", source);
        Assert.Contains("\"master_volume\"", source);
        Assert.Contains("\"unlocked_achievements\"", source);
        Assert.Contains("\"scores\"", source);
        Assert.Contains("value.MasterVolume", source);
        Assert.Contains("value.Stats", source);
        Assert.DoesNotContain("System.Reflection", source);
        Assert.DoesNotContain("GetProperties", source);
        Assert.DoesNotContain("GetFields", source);
        Assert.DoesNotContain("GetProperty", source);
        Assert.DoesNotContain("GetField", source);
    }

    [Fact]
    public void PersistenceGenerator_ReportsUnsupportedFields()
    {
        const string userCode = """
            using System.Collections.Generic;
            using Acacia.Engine.Persistence;

            namespace MyGame
            {
                [Options]
                public partial class BadOptions
                {
                    public Dictionary<string, int> Values { get; set; } = new Dictionary<string, int>();
                }
            }
            """;

        GeneratorRunResult result = RunPersistenceGenerator(userCode, out Compilation outputCompilation, out var diagnostics);

        Assert.Contains(diagnostics.Concat(outputCompilation.GetDiagnostics()), d => d.Id == "ACAPERSIST001");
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
                    public int Value { get; set; }
                }

                [Options]
                public partial class BadOptions
                {
                    public Nested Nested { get; set; } = new Nested();
                }
            }
            """;

        GeneratorRunResult result = RunPersistenceGenerator(userCode, out Compilation outputCompilation, out var diagnostics);

        Assert.Contains(diagnostics.Concat(outputCompilation.GetDiagnostics()), d => d.Id == "ACAPERSIST003");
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

        GeneratorRunResult result = RunPersistenceGenerator(userCode, out Compilation outputCompilation, out var diagnostics);

        Assert.Contains(diagnostics.Concat(outputCompilation.GetDiagnostics()), d => d.Id == "ACAPERSIST002");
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
            out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(
            outputCompilation.GetDiagnostics(),
            d => d.Severity == DiagnosticSeverity.Error);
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
                    public int Value { get; set; }
                }

                [Options]
                public sealed class EngineOptions
                {
                    public Nested Nested { get; set; } = new();
                    public Foreign.List<int> Values { get; set; } = new();
                }
            }
            """;

        GeneratorRunResult result = RunPersistenceGenerator(
            userCode,
            out Compilation outputCompilation,
            out var diagnostics);

        ImmutableArray<Diagnostic> allDiagnostics =
            diagnostics.Concat(outputCompilation.GetDiagnostics()).ToImmutableArray();
        Assert.Contains(allDiagnostics, d =>
            d.Id == "ACAPERSIST003" && d.GetMessage().Contains("Nested", StringComparison.Ordinal));
        Assert.Contains(allDiagnostics, d =>
            d.Id == "ACAPERSIST003" && d.GetMessage().Contains("Values", StringComparison.Ordinal));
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
                """)
            .WithProperties(new MetadataReferenceProperties(
                aliases: ImmutableArray.Create("foreign")));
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

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences()
            .Append(foreignPersistence)
            .ToArray();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "PersistenceForeignIdentityTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));
        GeneratorDriver driver = CSharpGeneratorDriver.Create(new PersistenceGenerator());
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation outputCompilation,
            out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(
            outputCompilation.GetDiagnostics(),
            d => d.Severity == DiagnosticSeverity.Error);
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
                    public int Value { get; set; }
                }

                [Options]
                public sealed class EngineOptions
                {
                    public ForeignEnumerable Value { get; set; } = new();
                }
            }
            """;

        GeneratorRunResult result = RunPersistenceGenerator(
            userCode,
            out Compilation outputCompilation,
            out var diagnostics);

        Assert.DoesNotContain(
            diagnostics.Concat(outputCompilation.GetDiagnostics()),
            d => d.Id == "ACAPERSIST001");
        Assert.Single(result.GeneratedSources);
    }

    [Fact]
    public void Bincode_RoundTripPrimitivesMatchesByteSequence()
    {
        // The encoder must produce byte-identical output to Rust's
        // bincode::serialize for the supported simple types. The reader is
        // the exact inverse.
        BincodeWriter w = new BincodeWriter(0);
        w.WriteU32(0x01020304);
        w.WriteF32(1.0f);
        w.WriteString("hi");
        w.WriteBool(true);
        w.WriteOptionTag(true);
        w.WriteI32(-1);

        byte[] bytes = w.ToArray();
        // Expected bytes:
        //   u32 0x01020304 -> 04 03 02 01 (LE)
        //   f32 1.0        -> 00 00 80 3F
        //   string "hi"    -> 02 00 00 00 00 00 00 00 68 69
        //   bool true      -> 01
        //   option(some)   -> 01
        //   i32 -1         -> FF FF FF FF
        Assert.Equal(new byte[]
        {
            0x04, 0x03, 0x02, 0x01,
            0x00, 0x00, 0x80, 0x3F,
            0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x68, 0x69,
            0x01,
            0x01,
            0xFF, 0xFF, 0xFF, 0xFF,
        }, bytes);

        BincodeReader r = new BincodeReader(bytes);
        Assert.Equal(0x01020304U, r.ReadU32());
        Assert.Equal(1.0f, r.ReadF32());
        Assert.Equal("hi", r.ReadString());
        Assert.True(r.ReadBool());
        Assert.True(r.ReadOptionTag());
        Assert.Equal(-1, r.ReadI32());
        Assert.True(r.IsExhausted);
    }

    [Fact]
    public void Bincode_RejectsInvalidWriterInputs()
    {
        Assert.Throws<ArgumentNullException>(WriteNullString);
        Assert.Throws<ArgumentOutOfRangeException>(WriteNegativeSequenceLength);

        static void WriteNullString()
        {
            BincodeWriter w = new BincodeWriter(0);
            w.WriteString(null!);
        }

        static void WriteNegativeSequenceLength()
        {
            BincodeWriter w = new BincodeWriter(0);
            w.WriteSeqLen(-1);
        }
    }

    [Fact]
    public void BehaviourGenerator_EmitsSchema4RecursiveAggregateStorageAndLayouts()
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
            out ImmutableArray<Diagnostic> diagnostics);

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(
            outputCompilation.GetDiagnostics(),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);

        string manifestSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument document = JsonDocument.Parse(
            ExtractGeneratedConstString(manifestSource, "Json"));
        JsonElement root = document.RootElement;
        Assert.Equal(6, root.GetProperty("schemaVersion").GetInt32());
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
        Assert.Equal(
            1,
            dynamicFields["Points"].GetProperty("defaultValue")[0]
                .GetProperty("X").GetInt32());
        Assert.Equal(
            "value",
            dynamicFields["Lookup"].GetProperty("defaultValue")[0][1]
                .GetProperty("Label").GetString());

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
            JsonStrings(aggregateFields["OptionalStats.Nested"], "memberPath"));
        Assert.Equal(
            "AggregateGame.ChildSettings",
            aggregateFields["OptionalStats.Child"].GetProperty("typeName").GetString());

        string serializer = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "ScriptSerializer.g.cs")
            .SourceText.ToString();
        Assert.DoesNotContain("WriteField(writer, \"Stats\"", serializer, StringComparison.Ordinal);
        Assert.DoesNotContain("WriteField(writer, \"Count\"", serializer, StringComparison.Ordinal);
    }

    [Fact]
    public void BehaviourGenerator_ReportsDeterministicAggregateShapeDiagnostics()
    {
        string depthTypes = string.Join(
            Environment.NewLine,
            Enumerable.Range(0, 17).Select(index =>
                index == 16
                    ? $"[Serializable] public sealed class Depth{index} {{ public int Value; }}"
                    : $"[Serializable] public sealed class Depth{index} {{ public Depth{index + 1} Next = new(); }}"));
        string userCode = $$"""
            using System;
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace InvalidAggregates
            {
                [Serializable] public sealed class CycleA { public CycleB Next = new(); }
                [Serializable] public sealed class CycleB { public CycleA Next = new(); }
                [Serializable] public sealed class NoDefault { public NoDefault(int value) { } public int Value; }
                [Serializable] public sealed class ConstructorWrites { public ConstructorWrites() { Value = 8; } public int Value; }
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

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out _,
            out ImmutableArray<Diagnostic> diagnostics);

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
        Assert.DoesNotContain(result.Diagnostics, diagnostic => diagnostic.Id == "ACACIA002");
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

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out _,
            out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic aggregateDiagnostic = Assert.Single(
            diagnostics.Where(diagnostic => diagnostic.Id == "ACACIA009"));
        Assert.Contains("Data.Unsupported", aggregateDiagnostic.GetMessage(), StringComparison.Ordinal);
        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Id == "ACACIA002");

        string serializer = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "ScriptSerializer.g.cs")
            .SourceText.ToString();
        Assert.DoesNotContain("WriteField(writer, \"Data\"", serializer, StringComparison.Ordinal);
    }

    [Fact]
    public void BehaviourGenerator_RejectsInvalidAggregateBaseChainsAndHiddenFields()
    {
        const string userCode = """
            using System;
            using Acacia.Engine;

            namespace AggregateHierarchyValidation
            {
                [Serializable]
                public class ConstructorBase
                {
                    public int X;
                    public ConstructorBase() { X = 5; }
                }

                [Serializable]
                public sealed class ConstructorDerived : ConstructorBase
                {
                    public int Y;
                }

                [Serializable]
                public class HiddenBase
                {
                    public int Value;
                }

                [Serializable]
                public sealed class HiddenDerived : HiddenBase
                {
                    public new int Value;
                }

                public class PlainBase
                {
                    public int BaseValue;
                }

                [Serializable]
                public sealed class SerializableDerived : PlainBase
                {
                    public int Own;
                }

                public partial class InvalidHierarchyScript : AcaciaScript
                {
                    public ConstructorDerived ConstructorData = new();
                    public HiddenDerived HiddenData = new();
                    public SerializableDerived PlainData = new();
                }
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out _,
            out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic[] aggregateDiagnostics = diagnostics
            .Where(diagnostic => diagnostic.Id == "ACACIA009")
            .OrderBy(diagnostic => diagnostic.GetMessage(), StringComparer.Ordinal)
            .ToArray();
        Assert.Equal(3, aggregateDiagnostics.Length);
        string messages = string.Join("\n", aggregateDiagnostics.Select(
            diagnostic => diagnostic.GetMessage()));
        Assert.Contains("ConstructorBase", messages, StringComparison.Ordinal);
        Assert.Contains("parameterless constructor contains executable code", messages, StringComparison.Ordinal);
        Assert.Contains("HiddenData.Value", messages, StringComparison.Ordinal);
        Assert.Contains("hidden duplicate serialized field name 'Value'", messages, StringComparison.Ordinal);
        Assert.Contains("non-[Serializable] base type 'AggregateHierarchyValidation.PlainBase'", messages, StringComparison.Ordinal);
        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Id == "ACACIA002");

        string serializer = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "ScriptSerializer.g.cs")
            .SourceText.ToString();
        Assert.DoesNotContain("WriteField(writer, \"ConstructorData\"", serializer, StringComparison.Ordinal);
        Assert.DoesNotContain("WriteField(writer, \"HiddenData\"", serializer, StringComparison.Ordinal);
        Assert.DoesNotContain("WriteField(writer, \"PlainData\"", serializer, StringComparison.Ordinal);
    }

    [Fact]
    public void BehaviourGenerator_AcceptsSerializableAggregateBaseChainWithTrivialConstructors()
    {
        const string userCode = """
            using System;
            using Acacia.Engine;

            namespace ValidAggregateHierarchy
            {
                [Serializable]
                public abstract class BaseSettings
                {
                    protected BaseSettings() { }
                    public int BaseValue = 4;
                }

                [Serializable]
                public sealed class Settings : BaseSettings
                {
                    public int OwnValue = 8;
                }

                public partial class ValidHierarchyScript : AcaciaScript
                {
                    public Settings Data = new();
                }
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out Compilation outputCompilation,
            out ImmutableArray<Diagnostic> diagnostics);

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(
            outputCompilation.GetDiagnostics(),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        string manifestSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument document = JsonDocument.Parse(
            ExtractGeneratedConstString(manifestSource, "Json"));
        JsonElement type = Assert.Single(document.RootElement.GetProperty("types").EnumerateArray());
        Assert.Equal(
            new[] { "Data.BaseValue", "Data.OwnValue" },
            type.GetProperty("fixedFields").EnumerateArray()
                .Select(field => field.GetProperty("name").GetString()));
    }

    [Fact]
    public void BehaviourGenerator_RejectsEmptyAggregateRootsAndCollectionRoles()
    {
        const string userCode = """
            using System;
            using Acacia.Engine;

            namespace EmptyAggregates
            {
                [Serializable] public struct EmptyStruct { }
                [Serializable] public sealed class EmptyClass { }

                [Serializable]
                public sealed class ContainsEmpty
                {
                    public int Value;
                    public EmptyStruct Empty;
                }

                public partial class EmptyAggregateScript : AcaciaScript
                {
                    public int Sentinel;
                    public EmptyStruct StructRoot;
                    public EmptyClass ClassRoot = new();
                    public EmptyStruct[] Items = Array.Empty<EmptyStruct>();
                    public ContainsEmpty NestedRoot = new();
                }
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out _,
            out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic[] aggregateDiagnostics = diagnostics
            .Where(diagnostic => diagnostic.Id == "ACACIA009")
            .OrderBy(diagnostic => diagnostic.GetMessage(), StringComparer.Ordinal)
            .ToArray();
        Assert.Equal(4, aggregateDiagnostics.Length);
        string messages = string.Join("\n", aggregateDiagnostics.Select(diagnostic => diagnostic.GetMessage()));
        Assert.Contains("ClassRoot", messages, StringComparison.Ordinal);
        Assert.Contains("StructRoot", messages, StringComparison.Ordinal);
        Assert.Contains("Items.element", messages, StringComparison.Ordinal);
        Assert.Contains("NestedRoot.Empty", messages, StringComparison.Ordinal);
        Assert.All(aggregateDiagnostics, diagnostic =>
            Assert.Contains("contains no serialized leaves", diagnostic.GetMessage(), StringComparison.Ordinal));
        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Id == "ACACIA002");

        string manifestSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument document = JsonDocument.Parse(
            ExtractGeneratedConstString(manifestSource, "Json"));
        JsonElement type = Assert.Single(document.RootElement.GetProperty("types").EnumerateArray());
        Assert.Equal(
            new[] { "Sentinel" },
            type.GetProperty("fixedFields").EnumerateArray()
                .Select(field => field.GetProperty("name").GetString()));
        Assert.Empty(type.GetProperty("dynamicFields").EnumerateArray());
        Assert.Empty(type.GetProperty("aggregateFields").EnumerateArray());
    }

    [Fact]
    public void BehaviourGenerator_ReportsUnsupportedAggregateInitializers()
    {
        const string userCode = """
            using System;
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace AggregateDefaults
            {
                [Serializable]
                public sealed class Settings
                {
                    public Settings() { }
                    public Settings(int value) { Value = value; }
                    public int Value;
                    public int ValueProperty { set => Value = value; }
                }

                [Serializable]
                public struct Pair
                {
                    public Pair(int value) { Value = value; }
                    public int Value;
                }

                public partial class InvalidDefaults : AcaciaScript
                {
                    public Settings Settings = new Settings(3);
                    public Settings PropertyInitializer = new() { ValueProperty = 5 };
                    public List<Pair> Values = new() { new Pair(4) };
                }
            }
            """;

        RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);
        Diagnostic[] initializerDiagnostics = diagnostics
            .Where(diagnostic => diagnostic.Id == "ACACIA010")
            .ToArray();
        Assert.Equal(3, initializerDiagnostics.Length);
        Assert.Contains(
            initializerDiagnostics,
            diagnostic => diagnostic.GetMessage().Contains("Settings", StringComparison.Ordinal));
        Assert.Contains(
            initializerDiagnostics,
            diagnostic => diagnostic.GetMessage().Contains("Values", StringComparison.Ordinal));
        Assert.Contains(
            initializerDiagnostics,
            diagnostic => diagnostic.GetMessage().Contains("PropertyInitializer", StringComparison.Ordinal));
    }

    [Fact]
    public void BehaviourGenerator_RejectsRuntimeSubtypeAggregateInitializers()
    {
        const string userCode = """
            using System;
            using Acacia.Engine;

            namespace AggregateSubtypeDefaults
            {
                [Serializable]
                public class BaseSettings
                {
                    public int Value = 3;
                }

                [Serializable]
                public sealed class DerivedSettings : BaseSettings
                {
                    public int Extra = 5;
                }

                [Serializable]
                public sealed class Container
                {
                    public BaseSettings Child = new DerivedSettings();
                }

                public partial class InvalidSubtypeDefaults : AcaciaScript
                {
                    public BaseSettings Root = new DerivedSettings();
                    public Container Nested = new();
                }
            }
            """;

        RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);
        Diagnostic[] initializerDiagnostics = diagnostics
            .Where(diagnostic => diagnostic.Id == "ACACIA010")
            .OrderBy(diagnostic => diagnostic.GetMessage(), StringComparer.Ordinal)
            .ToArray();

        Assert.Equal(2, initializerDiagnostics.Length);
        string messages = string.Join("\n", initializerDiagnostics.Select(
            diagnostic => diagnostic.GetMessage()));
        Assert.Contains("Root", messages, StringComparison.Ordinal);
        Assert.Contains("Nested.Child", messages, StringComparison.Ordinal);
        Assert.Contains("DerivedSettings", messages, StringComparison.Ordinal);
        Assert.Contains("BaseSettings", messages, StringComparison.Ordinal);
        Assert.All(initializerDiagnostics, diagnostic =>
            Assert.Contains("exact declared type", diagnostic.GetMessage(), StringComparison.Ordinal));
    }

    [Fact]
    public void BehaviourGenerator_EmitsRenamedFromAliasesForNestedAndCollectionPaths()
    {
        const string userCode = """
            using System;
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace RenameGame
            {
                [Serializable]
                public struct Leaf
                {
                    [RenamedFrom("OldValue")]
                    public int Value;
                    [RenamedFrom("OldLabel")]
                    public string Label;
                    [SerializeField, RenamedFrom("OldPrivate")]
                    private int _private;
                }

                [Serializable]
                public struct Settings
                {
                    [RenamedFrom("OldLeaf")]
                    public Leaf Leaf;
                }

                [Serializable]
                public class BaseSettings
                {
                    [RenamedFrom("OldBaseValue")]
                    public int BaseValue;
                }

                [Serializable]
                public sealed class DerivedSettings : BaseSettings
                {
                    public int CurrentValue;
                }

                [RenamedFrom("RenameGame.LegacyScript")]
                public partial class RenameScript : AcaciaScript
                {
                    [RenamedFrom("OldStats")]
                    public Settings Stats;
                    [RenamedFrom("OldItems")]
                    public List<Settings> Items = new();
                    public DerivedSettings Inherited = new();
                }
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out Compilation outputCompilation,
            out ImmutableArray<Diagnostic> diagnostics);

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(
            outputCompilation.GetDiagnostics(),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);

        string source = Assert.Single(
                result.GeneratedSources,
                generated => generated.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument document = JsonDocument.Parse(ExtractGeneratedConstString(source, "Json"));
        JsonElement root = document.RootElement;
        Assert.Equal(6, root.GetProperty("schemaVersion").GetInt32());
        JsonElement type = Assert.Single(root.GetProperty("types").EnumerateArray());
        Assert.Equal(
            new[] { "RenameGame.LegacyScript" },
            JsonStrings(type, "typeAliases"));

        ulong canonicalTypeId = XxHash64.Hash(Encoding.UTF8.GetBytes("RenameGame.RenameScript"));
        ulong aliasTypeId = XxHash64.Hash(Encoding.UTF8.GetBytes("RenameGame.LegacyScript"));
        string factorySource = Assert.Single(
                result.GeneratedSources,
                generated => generated.HintName == "ScriptFactory.g.cs")
            .SourceText.ToString();
        Assert.Contains("case \"RenameGame.LegacyScript\":", factorySource, StringComparison.Ordinal);
        Assert.Contains("case \"RenameGame.RenameScript\":", factorySource, StringComparison.Ordinal);
        Assert.Contains($"id = 0x{canonicalTypeId:X16}UL;", factorySource, StringComparison.Ordinal);
        Assert.DoesNotContain($"id = 0x{aliasTypeId:X16}UL;", factorySource, StringComparison.Ordinal);
        Assert.Contains(
            "instance = new global::RenameGame.RenameScript();",
            factorySource,
            StringComparison.Ordinal);

        string registrationSource = Assert.Single(
                result.GeneratedSources,
                generated => generated.HintName == "ScriptRegistration.g.cs")
            .SourceText.ToString();
        Assert.Contains(
            $"RegisterManagedScriptFactory<global::RenameGame.RenameScript>(0x{canonicalTypeId:X16}UL, Type_{canonicalTypeId:X16}, \"RenameGame.RenameScript\"",
            registrationSource,
            StringComparison.Ordinal);
        Assert.Contains(
            $"RegisterManagedScriptFactory(0x{canonicalTypeId:X16}UL, Type_{canonicalTypeId:X16}, \"RenameGame.LegacyScript\", 0x00, static () => new global::RenameGame.RenameScript());",
            registrationSource,
            StringComparison.Ordinal);
        Assert.DoesNotContain(
            $"RegisterManagedScriptFactory(0x{aliasTypeId:X16}UL",
            registrationSource,
            StringComparison.Ordinal);
        Assert.DoesNotContain(
            $"RegisterScript(0x{canonicalTypeId:X16}UL, \"RenameGame.LegacyScript\"",
            registrationSource,
            StringComparison.Ordinal);

        string serializerSource = Assert.Single(
                result.GeneratedSources,
                generated => generated.HintName == "ScriptSerializer.g.cs")
            .SourceText.ToString();
        Assert.Contains(
            "{ \"RenameGame.LegacyScript\", \"RenameGame.RenameScript\" }",
            serializerSource,
            StringComparison.Ordinal);

        JsonElement fixedLeaf = type.GetProperty("fixedFields").EnumerateArray()
            .Single(field => field.GetProperty("name").GetString() == "Stats.Leaf.Value");
        Assert.Equal(
            new[]
            {
                "OldStats.Leaf.OldValue",
                "OldStats.Leaf.Value",
                "OldStats.OldLeaf.OldValue",
                "OldStats.OldLeaf.Value",
                "Stats.Leaf.OldValue",
                "Stats.OldLeaf.OldValue",
                "Stats.OldLeaf.Value",
            },
            JsonStrings(fixedLeaf, "aliases"));

        JsonElement dynamicLeaf = type.GetProperty("dynamicFields").EnumerateArray()
            .Single(field => field.GetProperty("name").GetString() == "Stats.Leaf.Label");
        Assert.Contains("OldStats.OldLeaf.OldLabel", JsonStrings(dynamicLeaf, "aliases"));

        JsonElement privateLeaf = type.GetProperty("fixedFields").EnumerateArray()
            .Single(field => field.GetProperty("name").GetString() == "Stats.Leaf._private");
        Assert.Contains("Stats.Leaf.OldPrivate", JsonStrings(privateLeaf, "aliases"));

        JsonElement inheritedLeaf = type.GetProperty("fixedFields").EnumerateArray()
            .Single(field => field.GetProperty("name").GetString() == "Inherited.BaseValue");
        Assert.Equal(
            new[] { "Inherited.OldBaseValue" },
            JsonStrings(inheritedLeaf, "aliases"));

        JsonElement items = type.GetProperty("dynamicFields").EnumerateArray()
            .Single(field => field.GetProperty("name").GetString() == "Items");
        Assert.Equal(new[] { "OldItems" }, JsonStrings(items, "aliases"));
        JsonElement roleLeaf = items.GetProperty("elementLayout").EnumerateArray()
            .Single(leaf => leaf.GetProperty("path").GetString() == "Leaf.Value");
        Assert.Equal(
            new[] { "Leaf.OldValue", "OldLeaf.OldValue", "OldLeaf.Value" },
            JsonStrings(roleLeaf, "aliases"));

        JsonElement statsAggregate = type.GetProperty("aggregateFields").EnumerateArray()
            .Single(field => field.GetProperty("name").GetString() == "Stats");
        Assert.Equal(new[] { "OldStats" }, JsonStrings(statsAggregate, "aliases"));
        Assert.Equal(0, fixedLeaf.GetProperty("defaultValue").GetInt32());
    }

    [Fact]
    public void BehaviourGenerator_ReportsInvalidAndCollidingRenamedFromAliases()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace RenameErrors
            {
                [RenamedFrom("global::RenameErrors.Legacy")]
                [RenamedFrom("RenameErrors.Other")]
                public partial class InvalidAliases : AcaciaScript
                {
                    [RenamedFrom("Second")]
                    public int First;
                    public int Second;

                    [RenamedFrom("Same")]
                    [RenamedFrom("Same")]
                    public int Duplicate;

                    [RenamedFrom("Dotted.Name")]
                    public int Dotted;

                    [RenamedFrom("Current")]
                    public int Current;
                }


                public partial class Other : AcaciaScript
                {
                    public int Value;
                }
            }
            """;

        RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);
        Diagnostic[] renamed = diagnostics
            .Where(diagnostic => diagnostic.Id == "ACACIA011")
            .OrderBy(diagnostic => diagnostic.GetMessage(), StringComparer.Ordinal)
            .ToArray();

        Assert.Equal(6, renamed.Length);
        string messages = string.Join("\n", renamed.Select(diagnostic => diagnostic.GetMessage()));
        Assert.Contains("prior fully-qualified Acacia type name", messages, StringComparison.Ordinal);
        Assert.Contains("conflicts", messages, StringComparison.Ordinal);
        Assert.Contains("declared more than once", messages, StringComparison.Ordinal);
        Assert.Contains("single prior CLR field-name segment", messages, StringComparison.Ordinal);
        Assert.Contains("already the current name", messages, StringComparison.Ordinal);
        Assert.Contains("type ID", messages, StringComparison.Ordinal);
    }

    [Fact]
    public void BehaviourGenerator_RejectsReservedScriptMetadataAliasPaths()
    {
        const string userCode = """
            using System;
            using Acacia.Engine;

            namespace ReservedRename
            {
                [Serializable]
                public struct Settings
                {
                    public bool enabled;
                }

                public partial class ReservedAliases : AcaciaScript
                {
                    [RenamedFrom("__acacia")]
                    public int Value;

                    [RenamedFrom("__acacia")]
                    public Settings Nested;
                }
            }
            """;

        RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);
        string[] messages = diagnostics
            .Where(diagnostic => diagnostic.Id == "ACACIA011")
            .Select(diagnostic => diagnostic.GetMessage())
            .OrderBy(message => message, StringComparer.Ordinal)
            .ToArray();

        Assert.Equal(3, messages.Length);
        Assert.Contains(messages, message =>
            message.Contains("accepted path '__acacia'", StringComparison.Ordinal));
        Assert.Contains(messages, message =>
            message.Contains("accepted path '__acacia.enabled'", StringComparison.Ordinal));
        Assert.Equal(2, messages.Count(message =>
            message.Contains("reserved script metadata namespace", StringComparison.Ordinal)));
        Assert.Contains(messages, message =>
            message.Contains("conflicts with '__acacia'", StringComparison.Ordinal));
    }

    [Fact]
    public void BehaviourGenerator_RejectsReservedCanonicalScriptFieldPath()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace ReservedCanonical
            {
                public partial class ReservedField : AcaciaScript
                {
                    public int __acacia;
                }
            }
            """;

        RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);
        Diagnostic diagnostic = Assert.Single(
            diagnostics.Where(diagnostic => diagnostic.Id == "ACACIA011"));
        Assert.Contains("accepted path '__acacia'", diagnostic.GetMessage(), StringComparison.Ordinal);
        Assert.Contains(
            "reserved script metadata namespace",
            diagnostic.GetMessage(),
            StringComparison.Ordinal);
    }

    [Fact]
    public void BehaviourGenerator_BoundsRenamedFromCartesianExpansion()
    {
        RunBehaviourGenerator(BuildSource(12), out _, out ImmutableArray<Diagnostic> atLimit);
        Assert.DoesNotContain(atLimit, diagnostic => diagnostic.Id == "ACACIA011");

        RunBehaviourGenerator(BuildSource(13), out _, out ImmutableArray<Diagnostic> diagnostics);
        Diagnostic[] renamed = diagnostics
            .Where(diagnostic => diagnostic.Id == "ACACIA011")
            .ToArray();
        Assert.NotEmpty(renamed);
        Assert.All(renamed, diagnostic =>
            Assert.Contains("maximum is 4096", diagnostic.GetMessage(), StringComparison.Ordinal));

        static string BuildSource(int typeCount)
        {
            string types = string.Join(
                Environment.NewLine,
                Enumerable.Range(0, typeCount).Select(index =>
                    index == typeCount - 1
                        ? $"[Serializable] public struct Level{index} {{ public int Value; }}"
                        : $"[Serializable] public struct Level{index} {{ [RenamedFrom(\"OldNext\")] public Level{index + 1} Next; }}"));
            return $$"""
                using System;
                using Acacia.Engine;

                namespace RenameExpansion
                {
                    {{types}}
                    public partial class ExpansionScript : AcaciaScript
                    {
                        [RenamedFrom("OldRoot")]
                        public Level0 Root;
                    }
                }
                """;
        }
    }

    private static void AssertAggregateRole(JsonElement field, string layoutName, int expectedTag)
    {
        Assert.Equal(expectedTag, field.GetProperty(
            layoutName == "keyLayout" ? "keyTag" :
            layoutName == "valueLayout" ? "valueTag" : "elementTag").GetInt32());
        JsonElement[] layout = field.GetProperty(layoutName).EnumerateArray().ToArray();
        Assert.Equal(new[] { "X", "Label" }, layout.Select(leaf => leaf.GetProperty("path").GetString()));
        Assert.Equal(new[] { 1, 13 }, layout.Select(leaf => leaf.GetProperty("tag").GetInt32()));
    }

    private static string[] JsonStrings(JsonElement owner, string propertyName)
        => owner.GetProperty(propertyName).EnumerateArray()
            .Select(value => value.GetString()!)
            .ToArray();

    private sealed class TestAnalyzerConfigOptionsProvider : AnalyzerConfigOptionsProvider
    {
        public TestAnalyzerConfigOptionsProvider(Dictionary<string, string> globalOptions)
        {
            GlobalOptions = new TestAnalyzerConfigOptions(globalOptions);
        }

        public override AnalyzerConfigOptions GlobalOptions { get; }

        public override AnalyzerConfigOptions GetOptions(SyntaxTree tree) => GlobalOptions;

        public override AnalyzerConfigOptions GetOptions(AdditionalText textFile) => GlobalOptions;
    }

    private sealed class TestAnalyzerConfigOptions : AnalyzerConfigOptions
    {
        private readonly Dictionary<string, string> _options;

        public TestAnalyzerConfigOptions(Dictionary<string, string> options)
        {
            _options = options;
        }

        public override bool TryGetValue(string key, out string value)
            => _options.TryGetValue(key, out value!);
    }

    private sealed class InMemoryAdditionalText : AdditionalText
    {
        private readonly SourceText _text;

        public InMemoryAdditionalText(string path, string text)
        {
            Path = path;
            _text = SourceText.From(text, Encoding.UTF8);
        }

        public override string Path { get; }

        public override SourceText GetText(CancellationToken cancellationToken = default) => _text;
    }

    private static GeneratorRunResult RunPersistenceGenerator(
        string userCode,
        out Compilation outputCompilation,
        out ImmutableArray<Diagnostic> diagnostics)
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "PersistenceGeneratorDiagnosticTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(new PersistenceGenerator());
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out outputCompilation, out diagnostics);
        return Assert.Single(driver.GetRunResult().Results);
    }

    private static GeneratorRunResult RunBehaviourGenerator(
        string userCode,
        out Compilation outputCompilation,
        out ImmutableArray<Diagnostic> diagnostics)
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationAggregateTest",
            new[] { tree },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out outputCompilation,
            out diagnostics);
        return Assert.Single(driver.GetRunResult().Results);
    }

    private static GeneratorRunResult RunDataAssetGenerator(
        string userCode,
        out Compilation outputCompilation,
        out ImmutableArray<Diagnostic> diagnostics)
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "DataAssetGeneratorIdentityTest",
            new[] { tree },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new DataAssetGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out outputCompilation,
            out diagnostics);
        return Assert.Single(driver.GetRunResult().Results);
    }

    private static GeneratorRunResult RunNetworkingGenerator(
        string userCode,
        out Compilation outputCompilation,
        out ImmutableArray<Diagnostic> diagnostics)
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "NetworkingGeneratorDiagnosticTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary, allowUnsafe: true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(new NetworkingGenerator());
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out outputCompilation, out diagnostics);
        return Assert.Single(driver.GetRunResult().Results);
    }

    private static MetadataReference[] PlatformReferences()
    {
        string? trustedPlatformAssemblies = (string?)AppContext.GetData("TRUSTED_PLATFORM_ASSEMBLIES");
        Assert.False(string.IsNullOrWhiteSpace(trustedPlatformAssemblies));

        List<MetadataReference> references = trustedPlatformAssemblies
            .Split(Path.PathSeparator)
            .Select(path => MetadataReference.CreateFromFile(path))
            .ToList<MetadataReference>();
        references.Add(MetadataReference.CreateFromFile(typeof(InputAction).Assembly.Location));
        return references.ToArray();
    }

    private static string ReferenceDescriptorJson(
        string declaredType,
        params string[] implementers)
    {
        string entries = string.Join(
            ",",
            implementers.Select(fullName =>
                $"{{\"full_name\":\"{fullName}\",\"type_id\":{XxHash64.Hash(Encoding.UTF8.GetBytes(fullName))}}}"));
        return $"{{\"kind\":\"reference\",\"contract\":{{\"declared_type\":\"{declaredType}\",\"implementers\":[{entries}]}}}}";
    }

    private static string ExtractGeneratedVerbatimString(string source, string propertyName)
    {
        string prefix = propertyName + " => @\"";
        int start = source.IndexOf(prefix, StringComparison.Ordinal);
        Assert.True(start >= 0, $"generated source is missing {propertyName}");
        start += prefix.Length;
        int end = source.IndexOf("\";", start, StringComparison.Ordinal);
        Assert.True(end >= start, $"generated source has an unterminated {propertyName}");
        return source.Substring(start, end - start).Replace("\"\"", "\"");
    }

    private static string ExtractGeneratedConstString(string source, string fieldName)
    {
        VariableDeclaratorSyntax field = CSharpSyntaxTree.ParseText(source)
            .GetRoot()
            .DescendantNodes()
            .OfType<VariableDeclaratorSyntax>()
            .Single(candidate => candidate.Identifier.ValueText == fieldName);
        LiteralExpressionSyntax literal = Assert.IsType<LiteralExpressionSyntax>(
            field.Initializer?.Value);
        return Assert.IsType<string>(literal.Token.Value);
    }

    // BCL references only, with every real Acacia.* assembly filtered out so a
    // test can supply its OWN minimal "Acacia.Engine" (with a single unambiguous
    // AcaciaScript) as an emitted image reference. Ambiguous AcaciaScript
    // definitions would make Compilation.GetTypeByMetadataName return null.
    private static List<MetadataReference> CoreReferencesWithoutEngine()
    {
        string? trustedPlatformAssemblies = (string?)AppContext.GetData("TRUSTED_PLATFORM_ASSEMBLIES");
        Assert.False(string.IsNullOrWhiteSpace(trustedPlatformAssemblies));

        return trustedPlatformAssemblies!
            .Split(Path.PathSeparator)
            .Where(path => !Path.GetFileName(path).StartsWith("Acacia.", StringComparison.Ordinal))
            .Select(path => (MetadataReference)MetadataReference.CreateFromFile(path))
            .ToList();
    }

    // A minimal stand-in for Acacia.Engine that defines exactly one public
    // AcaciaScript base. Assembly name is "Acacia.Engine" so the generator's
    // referenced-assembly scan recognizes game/script assemblies that reference it.
    private static MetadataReference FakeEngineReference() => CompileReference(
        "Acacia.Engine",
        """
        namespace Acacia.Engine
        {
            public abstract class AcaciaScript { }
        }
        """);

    private static MetadataReference CompileReference(
        string assemblyName,
        string source,
        params MetadataReference[] extraReferences)
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText(source);
        List<MetadataReference> references = CoreReferencesWithoutEngine();
        references.AddRange(extraReferences);
        CSharpCompilation compilation = CSharpCompilation.Create(
            assemblyName,
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        using MemoryStream stream = new MemoryStream();
        Microsoft.CodeAnalysis.Emit.EmitResult emit = compilation.Emit(stream);
        Assert.True(
            emit.Success,
            string.Join(Environment.NewLine, emit.Diagnostics.Select(d => d.ToString())));
        stream.Seek(0, SeekOrigin.Begin);
        return MetadataReference.CreateFromStream(stream);
    }
}
