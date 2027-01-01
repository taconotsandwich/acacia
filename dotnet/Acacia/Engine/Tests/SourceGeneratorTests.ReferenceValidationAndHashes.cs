using System.Collections.Immutable;
using System.Text;
using System.Text.Json;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;
using XxHash3 = Acacia.Shared.XxHash3;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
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
            .Where(diagnostic =>
                diagnostic.Id == "ACACIA013"
                && diagnostic.GetMessage().Contains("accessible parameterless constructor", StringComparison.Ordinal)
            )
            .ToArray();
        Assert.Equal(2, inaccessible.Length);
        Assert.Contains(inaccessible, diagnostic =>
            diagnostic.GetMessage().Contains("PrivateThing", StringComparison.Ordinal)
        );
        Assert.Contains(inaccessible, diagnostic =>
            diagnostic.GetMessage().Contains("ProtectedThing", StringComparison.Ordinal)
        );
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

        Diagnostic diagnostic = Assert.Single(diagnostics.Where(candidate => candidate.Id == "ACACIA013"));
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

        Diagnostic[] referenceDiagnostics = diagnostics.Where(diagnostic => diagnostic.Id == "ACACIA013").ToArray();
        Assert.Contains(referenceDiagnostics, diagnostic =>
            diagnostic.GetMessage().Contains("BadThing.Lost", StringComparison.Ordinal)
            && diagnostic.GetMessage().Contains("System.Object", StringComparison.Ordinal)
        );
        Assert.Contains(referenceDiagnostics, diagnostic =>
            diagnostic.GetMessage().Contains("BadThing.Hidden", StringComparison.Ordinal)
            && diagnostic.GetMessage().Contains("RID mini-layout", StringComparison.Ordinal)
        );
        Assert.Contains(referenceDiagnostics, diagnostic =>
            diagnostic.GetMessage().Contains("Values", StringComparison.Ordinal)
            && diagnostic.GetMessage().Contains("dictionary key type", StringComparison.Ordinal)
        );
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

        Diagnostic[] referenceDiagnostics = diagnostics.Where(diagnostic => diagnostic.Id == "ACACIA013").ToArray();
        Assert.Contains(referenceDiagnostics, diagnostic =>
            diagnostic.GetMessage().Contains("BaseThing.Value", StringComparison.Ordinal)
            && diagnostic.GetMessage().Contains("hidden", StringComparison.Ordinal)
        );
        Assert.Contains(referenceDiagnostics, diagnostic =>
            diagnostic.GetMessage().Contains("BaseThing.Secret", StringComparison.Ordinal)
            && diagnostic.GetMessage().Contains("inaccessible", StringComparison.Ordinal)
        );
        Assert.DoesNotContain(referenceDiagnostics, diagnostic =>
            diagnostic.GetMessage().Contains("BaseThing.Stable", StringComparison.Ordinal)
        );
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
            diagnostic.GetMessage().Contains("IBox", StringComparison.Ordinal)
        );
        Assert.Contains(diagnostics, diagnostic =>
            diagnostic.GetMessage().Contains("System.String", StringComparison.Ordinal)
        );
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
            out ImmutableArray<Diagnostic> diagnostics
        );

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error
        );

        string manifestSource = Assert
            .Single(result.GeneratedSources, generated => generated.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument manifest = JsonDocument.Parse(ExtractGeneratedConstString(manifestSource, "Json"));
        string[] referenceTypes = manifest
            .RootElement.GetProperty("referenceTypes")
            .EnumerateArray()
            .Select(type => type.GetProperty("fullName").GetString()!)
            .ToArray();
        Assert.Equal(
            new[] { "GenericReferenceGame.Box<System.Int32>", "GenericReferenceGame.Box<System.String>" },
            referenceTypes
        );
        Assert.All(manifest.RootElement.GetProperty("referenceTypes").EnumerateArray(), type =>
            Assert.Equal(
                XxHash64.Hash(Encoding.UTF8.GetBytes(type.GetProperty("fullName").GetString()!)),
                type.GetProperty("typeId").GetUInt64()
            )
        );

        string factory = Assert
            .Single(result.GeneratedSources, generated => generated.HintName == "ReferenceFactoryRegistration.g.cs")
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
            out ImmutableArray<Diagnostic> diagnostics
        );

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error
        );

        string manifestSource = Assert
            .Single(result.GeneratedSources, generated => generated.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument manifest = JsonDocument.Parse(ExtractGeneratedConstString(manifestSource, "Json"));
        JsonElement referenceType = Assert.Single(manifest.RootElement.GetProperty("referenceTypes").EnumerateArray());
        Assert.Equal(
            "NestedGenericReferenceGame.Container<System.Int32>.Payload<System.Collections.Generic.List<System.Int64>>",
            referenceType.GetProperty("fullName").GetString()
        );

        string factory = Assert
            .Single(result.GeneratedSources, generated => generated.HintName == "ReferenceFactoryRegistration.g.cs")
            .SourceText.ToString();
        Assert.Contains(
            "new global::NestedGenericReferenceGame.Container<int>.Payload<global::System.Collections.Generic."
                + "List<long>>()",
            factory,
            StringComparison.Ordinal
        );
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

        Diagnostic diagnostic = Assert.Single(diagnostics.Where(candidate => candidate.Id == "ACACIA009"));
        Assert.Contains("Map.key.Ref", diagnostic.GetMessage(), StringComparison.Ordinal);
        Assert.Contains("RID dictionary keys are forbidden", diagnostic.GetMessage(), StringComparison.Ordinal);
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

        Assert.Contains(diagnostics, diagnostic => diagnostic.Id == "ACASER001");
        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Id is "ACACIA012" or "ACACIA013" or "ACACIA014");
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
    public void InputActionsGenerator_EmitsUserScopedHandlesWithConstantIds()
    {
        const string asset = """
type = "acacia.input.inputactionmap"

[maps.Gameplay.actions.Jump]
type = "Button"

[maps.Gameplay.actions.Move]
type = "Vector2"

[maps.Gameplay.actions.Any]
type = "PassThrough"
""";

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            "namespace Test { }",
            cancellationToken: TestContext.Current.CancellationToken
        );
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "InputGeneratorTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );

        var additionalText = new InMemoryAdditionalText("/tmp/input.acaciadata", asset);
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new InputActionsGenerator().AsSourceGenerator() },
            additionalTexts: new[] { additionalText }
        );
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

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult generated = Assert.Single(result.GeneratedSources);
        string source = generated.SourceText.ToString();

        string Handle(string type, string path, string descriptor) =>
            $"HandleAccess<{type}>.Create(_user, 0x{XxHash64.Hash(Encoding.UTF8.GetBytes(path)):X16}UL, \"{path}\", "
            + $"global::Acacia.Engine.CompilerServices.{descriptor});";
        Assert.Contains("For(InputUser user) => new ", source);
        Assert.Contains("public GameplayActions Gameplay => new GameplayActions(_user);", source);
        Assert.Contains("public InputAction<bool> Jump =>", source);
        Assert.Contains(Handle("bool", "Gameplay/Jump", "InputTypes.Button"), source);
        Assert.Contains(Handle("Vector2", "Gameplay/Move", "InputTypes.Vector2"), source);
        Assert.Contains(Handle("InputValue", "Gameplay/Any", "InputTypes.Value"), source);
        Assert.DoesNotContain("ResolveAction", source);
        Assert.DoesNotContain("InputButtonAction", source);
        Assert.DoesNotContain("InputVector2Action", source);
    }

    [Fact]
    public void InputActionsGenerator_EmitsEditorDeclaredValueTypes()
    {
        const string asset = """
type = "acacia.input.inputactionmap"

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

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            "namespace Test { }",
            cancellationToken: TestContext.Current.CancellationToken
        );
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "InputGeneratorTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );

        var additionalText = new InMemoryAdditionalText("/tmp/input.acaciadata", asset);
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new InputActionsGenerator().AsSourceGenerator() },
            additionalTexts: new[] { additionalText }
        );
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

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult generated = Assert.Single(result.GeneratedSources);
        string source = generated.SourceText.ToString();
        ulong typeId = XxHash64.Hash(Encoding.UTF8.GetBytes("Acacia.InputValueType:HandJoint"));
        ulong schemaHash = XxHash64.Hash(
            Encoding.UTF8.GetBytes(
                "Acacia.InputValueSchema:HandJoint\0Position:Vector3\0Rotation:Quaternion\0Tracked:bool"
            )
        );

        Assert.Contains("public readonly struct HandJoint", source);
        Assert.Contains("public Vector3 Position { get; }", source);
        Assert.Contains("public Quaternion Rotation { get; }", source);
        Assert.Contains("public bool Tracked { get; }", source);
        Assert.Contains("public static class ValueTypes", source);
        Assert.Contains("public static InputValueType<HandJoint> HandJoint { get; }", source);
        Assert.Contains(
            $"InputValueType<HandJoint>.Custom(\"HandJoint\", {typeId}UL, {schemaHash}UL, 29, TryReadHandJoint);",
            source
        );
        Assert.Contains($"value.TryGetCustom({typeId}UL, {schemaHash}UL", source);
        Assert.Contains(", 29, TryReadHandJoint);", source);
        Assert.Contains("memory.Length != 29", source);
        ulong leftIndexTip = XxHash64.Hash(Encoding.UTF8.GetBytes("XR/LeftIndexTip"));
        Assert.Contains(
            $"HandleAccess<HandJoint>.Create(_user, 0x{leftIndexTip:X16}UL, \"XR/LeftIndexTip\", ValueTypes.HandJoint)"
                + ";",
            source
        );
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
        Assert.Equal(
            0x7B449B1AB6E5C385UL,
            XxHash3.Hash(Encoding.UTF8.GetBytes("acacia_net::core::message::SnapshotProbe"))
        );
    }
}
