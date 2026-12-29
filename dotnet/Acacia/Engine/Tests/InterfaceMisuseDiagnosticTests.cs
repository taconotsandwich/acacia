using System.Collections.Immutable;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public class InterfaceMisuseDiagnosticTests
{
    private static ImmutableArray<Diagnostic> RunGenerator(string source)
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText(source);

        var references = new[] { MetadataReference.CreateFromFile(typeof(object).Assembly.Location) };

        CSharpCompilation compilation = CSharpCompilation.Create(
            "Acacia.Engine",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );

        var generator = new BehaviourRegistrationGenerator();
        GeneratorDriver driver = CSharpGeneratorDriver.Create(generator);
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out _);

        return driver.GetRunResult().Diagnostics.Where(d => d.Id == "ACACIA001").ToImmutableArray();
    }

    // Stub declarations shared by all tests. The using directive must come
    // before the namespace block to avoid CS1529 in the synthetic compilation.
    private const string Stubs =
        @"
using Acacia.Engine;
namespace Acacia.Engine
{
    public readonly struct Entity {}
    public abstract class Component { public Entity Entity { get; set; } }
    public abstract class AcaciaScript : Component {}
    public readonly record struct AssetId(System.Guid Value);
    public abstract class Asset { public AssetId Id { get; init; } }
    [System.AttributeUsage(System.AttributeTargets.Class, Inherited = false)]
    public sealed class AssetCatalogTypeAttribute : System.Attribute
    {
        public AssetCatalogTypeAttribute(string key) { Key = key; }
        public string Key { get; }
    }
    [AssetCatalogType(""Node"")]
    public sealed class NodeAsset : Asset {}
    public readonly record struct AssetRef<T>(AssetId Id) where T : Asset
    {
        public static AssetRef<T> Empty => default;
        public static AssetRef<T> From(System.Guid value) => default;
        public static AssetRef<T> Parse(string value) => default;
    }
    public interface IAwake { void Awake(); }
    public interface IStart { void Start(); }
    public interface IUpdate { void Update(); }
    public interface IFixedUpdate { void FixedUpdate(); }
    public interface ILateUpdate { void LateUpdate(); }
    public interface IOnDestroy { void OnDestroy(); }
    public interface IOnEnable { void OnEnable(); }
    public interface IOnDisable { void OnDisable(); }
    public interface IHandle<TEvent> { void Handle(TEvent e); }
}
    ";

    // Unified field model test harness.
    private const string FieldStubs =
        Stubs
        + @"
namespace Acacia.Engine
{
    public sealed class SerializeFieldAttribute : System.Attribute { }
}
";

    private const string AssetFieldStubs =
        @"using Acacia.Engine.Rendering;
"
        + FieldStubs
        + @"
namespace Acacia.Engine
{
    public abstract class AcaciaDataAsset : Asset { }
    namespace Rendering
    {
        public sealed class TextureAsset : Asset { }
    }
}
";

    private static MetadataReference[] GetCoreReferences()
    {
        var runtimeDir = System.IO.Path.GetDirectoryName(typeof(object).Assembly.Location)!;
        return new[]
        {
            MetadataReference.CreateFromFile(typeof(object).Assembly.Location),
            MetadataReference.CreateFromFile(System.IO.Path.Combine(runtimeDir, "System.Runtime.dll")),
            MetadataReference.CreateFromFile(System.IO.Path.Combine(runtimeDir, "System.Collections.dll")),
        };
    }

    private static string? RunGeneratorAndGetSource(string source, string fileName)
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText(source);

        CSharpCompilation compilation = CSharpCompilation.Create(
            "Acacia.Engine",
            new[] { tree },
            GetCoreReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );

        var generator = new BehaviourRegistrationGenerator();
        GeneratorDriver driver = CSharpGeneratorDriver.Create(generator);
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out _);

        var results = driver.GetRunResult().Results[0].GeneratedSources;
        foreach (var generated in results)
        {
            if (generated.HintName == fileName)
            {
                return generated.SourceText.ToString();
            }
        }

        return null;
    }

    private static ImmutableArray<Diagnostic> RunGeneratorForUnsupportedFields(string source)
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText(source);

        CSharpCompilation compilation = CSharpCompilation.Create(
            "Acacia.Engine",
            new[] { tree },
            GetCoreReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );

        var generator = new BehaviourRegistrationGenerator();
        GeneratorDriver driver = CSharpGeneratorDriver.Create(generator);
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out _);

        return driver.GetRunResult().Diagnostics.Where(d => d.Id == "ACASER001").ToImmutableArray();
    }

    private static ImmutableArray<Diagnostic> RunGeneratorErrors(string source)
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText(source);

        CSharpCompilation compilation = CSharpCompilation.Create(
            "Acacia.Engine",
            new[] { tree },
            GetCoreReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );

        var generator = new BehaviourRegistrationGenerator();
        GeneratorDriver driver = CSharpGeneratorDriver.Create(generator);
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out _);

        return driver.GetRunResult().Diagnostics.Where(d => d.Severity == DiagnosticSeverity.Error).ToImmutableArray();
    }

    private static ImmutableArray<Diagnostic> RunGeneratorForAcacia005(string source)
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText(source);

        CSharpCompilation compilation = CSharpCompilation.Create(
            "Acacia.Engine",
            new[] { tree },
            GetCoreReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );

        var generator = new BehaviourRegistrationGenerator();
        GeneratorDriver driver = CSharpGeneratorDriver.Create(generator);
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out _);

        return driver.GetRunResult().Diagnostics.Where(d => d.Id == "ACACIA005").ToImmutableArray();
    }

    [Fact]
    public void AcaciaScriptSubclass_WithIUpdate_NoDiagnostic()
    {
        string source =
            Stubs
            + @"
class PlayerController : AcaciaScript, IUpdate
{
    public void Update() {}
}
";
        var diagnostics = RunGenerator(source);
        Assert.Empty(diagnostics);
    }

    [Fact]
    public void NestedAcaciaScript_ReportsAcacia005()
    {
        string source =
            Stubs
            + @"
class Outer
{
    class InnerScript : AcaciaScript {}
}
";
        var diagnostics = RunGeneratorForAcacia005(source);
        Assert.Single(diagnostics);
        Assert.Equal("ACACIA005", diagnostics[0].Id);
        Assert.Contains("Outer.InnerScript", diagnostics[0].GetMessage());
    }

    [Fact]
    public void GenericAcaciaScript_ReportsAcacia005()
    {
        string source =
            Stubs
            + @"
class GenericScript<T> : AcaciaScript {}
";
        var diagnostics = RunGeneratorForAcacia005(source);
        Assert.Single(diagnostics);
        Assert.Equal("ACACIA005", diagnostics[0].Id);
        Assert.Contains("GenericScript", diagnostics[0].GetMessage());
    }

    [Fact]
    public void PlainClass_WithIStart_ReportsAcacia001()
    {
        string source =
            Stubs
            + @"
class Oops : IStart
{
    public void Start() {}
}
";
        var diagnostics = RunGenerator(source);
        Assert.Single(diagnostics);
        var d = diagnostics[0];
        Assert.Equal("ACACIA001", d.Id);
        Assert.Equal(DiagnosticSeverity.Error, d.Severity);
        Assert.Contains("Oops", d.GetMessage());
        Assert.Contains("IStart", d.GetMessage());
        Assert.Contains("AcaciaScript", d.GetMessage());
    }

    [Fact]
    public void MultipleInterfaces_DifferentFamilies_OneErrorPerInterface()
    {
        string source =
            Stubs
            + @"
class Confused : IUpdate, IStart
{
    public void Update() {}
    public void Start() {}
}
";
        var diagnostics = RunGenerator(source);
        Assert.Equal(2, diagnostics.Length);

        var messages = diagnostics.Select(d => d.GetMessage()).ToList();
        Assert.Contains(messages, m => m.Contains("IUpdate") && m.Contains("AcaciaScript"));
        Assert.Contains(messages, m => m.Contains("IStart") && m.Contains("AcaciaScript"));
    }

    [Fact]
    public void AbstractClass_WithLifecycleInterface_NoDiagnostic()
    {
        string source =
            Stubs
            + @"
abstract class BaseScript : IUpdate
{
    public abstract void Update();
}
";
        var diagnostics = RunGenerator(source);
        Assert.Empty(diagnostics);
    }

    [Fact]
    public void ClassWithNoCallbackInterfaces_NoDiagnostic()
    {
        string source =
            Stubs
            + @"
class PlainOldClass
{
    public void DoStuff() {}
}
";
        var diagnostics = RunGenerator(source);
        Assert.Empty(diagnostics);
    }

    [Fact]
    public void PlainClass_WithIHandle_ReportsAcacia001()
    {
        string source =
            Stubs
            + @"
public struct DamageEvent {}
class Oops : IHandle<DamageEvent>
{
    public void Handle(DamageEvent e) {}
}
";
        var diagnostics = RunGenerator(source);
        Assert.Single(diagnostics);
        var d = diagnostics[0];
        Assert.Equal("ACACIA001", d.Id);
        Assert.Contains("Oops", d.GetMessage());
        Assert.Contains("IHandle", d.GetMessage());
        Assert.Contains("AcaciaScript", d.GetMessage());
    }

    // ---- Unified field model tests ----

    [Fact]
    public void FixedFields_PublicWithoutAttribute_CollectedInManifest()
    {
        string source =
            FieldStubs
            + @"
partial class PlayerController : AcaciaScript
{
    public float Speed;
    public int Health;
}
";
        // Public value fields are auto-collected as ECS fixed fields (the manifest
        // the weaver consumes to blob-back them) even without [SerializeField].
        string? manifest = RunGeneratorAndGetSource(source, "GeneratedEcsFieldManifest.g.cs");
        Assert.NotNull(manifest);
        Assert.Contains("Speed", manifest);
        Assert.Contains("Health", manifest);
    }

    [Fact]
    public void FixedField_Bool_IsOneByteSlotInManifest()
    {
        string source =
            FieldStubs
            + @"
partial class ToggleScript : AcaciaScript
{
    public bool IsActive;
}
";
        // A bool occupies a 1-byte (u8) fixed slot in the ECS field blob.
        string? manifest = RunGeneratorAndGetSource(source, "GeneratedEcsFieldManifest.g.cs");
        Assert.NotNull(manifest);
        string json = SourceGeneratorTests.ExtractGeneratedConstString(manifest, "Json");
        Assert.Contains("IsActive", json);
        Assert.Contains("\"rustType\":\"u8\"", json);
        Assert.Contains("\"size\":1", json);
    }

    [Fact]
    public void FixedField_NonSerialized_ExcludedFromManifest()
    {
        string source =
            FieldStubs
            + @"
partial class MixedScript : AcaciaScript
{
    public float Speed;
    [System.NonSerialized] public string Ignored;
}
";
        string? manifest = RunGeneratorAndGetSource(source, "GeneratedEcsFieldManifest.g.cs");
        Assert.NotNull(manifest);
        Assert.Contains("Speed", manifest);
        Assert.DoesNotContain("Ignored", manifest);
    }

    [Fact]
    public void NativeField_UnsupportedSerializedField_ReportsAcaser001()
    {
        string source =
            FieldStubs
            + @"
class BadScript : AcaciaScript
{
    public object BadField;
}
";
        var diagnostics = RunGeneratorForUnsupportedFields(source);
        Assert.Single(diagnostics);
        Assert.Equal("ACASER001", diagnostics[0].Id);
        Assert.StartsWith("Field 'BadField' on 'BadScript' uses '", diagnostics[0].GetMessage());
        Assert.Contains("which the ECS data layer cannot store: ", diagnostics[0].GetMessage());
        Assert.Contains("[NonSerialized]", diagnostics[0].GetMessage());
    }

    [Fact]
    public void NativeField_BareAssetField_ReportsAcaser001()
    {
        string source =
            AssetFieldStubs
            + @"
class Hero : AcaciaScript
{
    public TextureAsset Icon;
}
";
        var diagnostics = RunGeneratorForUnsupportedFields(source);
        Diagnostic diagnostic = Assert.Single(diagnostics);
        Assert.Equal("ACASER001", diagnostic.Id);
        Assert.Equal(DiagnosticSeverity.Error, diagnostic.Severity);
        Assert.Equal(
            "Field 'Icon' on 'Hero' uses 'Acacia.Engine.Rendering.TextureAsset', "
                + "which the ECS data layer cannot store: a script holds an asset by its ID; "
                + "use AssetRef<TextureAsset>, or mark it [NonSerialized] to leave it out",
            diagnostic.GetMessage()
        );
    }

    [Fact]
    public void NativeField_SerializeFieldPrivateBareAsset_ReportsAcaser001()
    {
        string source =
            AssetFieldStubs
            + @"
class Hero : AcaciaScript
{
    [SerializeField] private TextureAsset _icon;
}
";
        var diagnostics = RunGeneratorForUnsupportedFields(source);
        Diagnostic diagnostic = Assert.Single(diagnostics);
        Assert.Equal("ACASER001", diagnostic.Id);
        Assert.Equal(DiagnosticSeverity.Error, diagnostic.Severity);
        Assert.Equal(
            "Field '_icon' on 'Hero' uses 'Acacia.Engine.Rendering.TextureAsset', "
                + "which the ECS data layer cannot store: a script holds an asset by its ID; "
                + "use AssetRef<TextureAsset>, or mark it [NonSerialized] to leave it out",
            diagnostic.GetMessage()
        );
    }

    [Fact]
    public void NativeField_NullableBareAssetField_ReportsAcaser001()
    {
        string source =
            AssetFieldStubs
            + @"
#nullable enable
class Hero : AcaciaScript
{
    public TextureAsset? Icon;
}
";
        var diagnostics = RunGeneratorForUnsupportedFields(source);
        Diagnostic diagnostic = Assert.Single(diagnostics);
        Assert.Equal("ACASER001", diagnostic.Id);
        Assert.Equal(
            "Field 'Icon' on 'Hero' uses 'Acacia.Engine.Rendering.TextureAsset', "
                + "which the ECS data layer cannot store: a script holds an asset by its ID; "
                + "use AssetRef<TextureAsset>, or mark it [NonSerialized] to leave it out",
            diagnostic.GetMessage()
        );
    }

    [Fact]
    public void NativeField_NestedBareAssetField_UsesContainingTypeInSuggestion()
    {
        string source =
            AssetFieldStubs
            + @"
namespace Game
{
    public static class Outer
    {
        public sealed class CustomAsset : Acacia.Engine.Asset { }
    }
    class Hero : Acacia.Engine.AcaciaScript
    {
        public Outer.CustomAsset Icon;
    }
}
";
        var diagnostics = RunGeneratorForUnsupportedFields(source);
        Diagnostic diagnostic = Assert.Single(diagnostics);
        Assert.Equal(
            "Field 'Icon' on 'Hero' uses 'Game.Outer.CustomAsset', "
                + "which the ECS data layer cannot store: a script holds an asset by its ID; "
                + "use AssetRef<Outer.CustomAsset>, or mark it [NonSerialized] to leave it out",
            diagnostic.GetMessage()
        );
    }

    [Fact]
    public void NativeField_BareAssetAllowedForms_ReportNoAcaser001()
    {
        string source =
            AssetFieldStubs
            + @"
class Hero : AcaciaScript
{
    public AssetRef<TextureAsset> Icon;
    [System.NonSerialized] public TextureAsset Ignored;
    private TextureAsset _privateIcon;
}
";
        Assert.Empty(RunGeneratorForUnsupportedFields(source));
        Assert.Empty(RunGeneratorErrors(source));
    }

    [Fact]
    public void NativeField_DataAssetField_ReportsAcaser001()
    {
        string source =
            AssetFieldStubs
            + @"
namespace Game
{
    public sealed class MyDataAsset : Acacia.Engine.AcaciaDataAsset { }
    class Hero : Acacia.Engine.AcaciaScript
    {
        public MyDataAsset Data;
    }
}
";
        var diagnostics = RunGeneratorForUnsupportedFields(source);
        Diagnostic diagnostic = Assert.Single(diagnostics);
        Assert.Equal("ACASER001", diagnostic.Id);
        Assert.Equal(
            "Field 'Data' on 'Hero' uses 'Game.MyDataAsset', "
                + "which the ECS data layer cannot store: a script holds an asset by its ID; "
                + "use AssetRef<MyDataAsset>, or mark it [NonSerialized] to leave it out",
            diagnostic.GetMessage()
        );
    }

    [Fact]
    public void NativeField_AssetRefToDataAsset_ReportsNoErrorsAndIsFixedSlot()
    {
        string source =
            AssetFieldStubs
            + @"
namespace Game
{
    public sealed class MyDataAsset : Acacia.Engine.AcaciaDataAsset { }
    public partial class Hero : Acacia.Engine.AcaciaScript
    {
        public Acacia.Engine.AssetRef<MyDataAsset> Data;
    }
}
";
        Assert.Empty(RunGeneratorErrors(source));
        string? manifest = RunGeneratorAndGetSource(source, "GeneratedEcsFieldManifest.g.cs");
        Assert.NotNull(manifest);
        string json = SourceGeneratorTests.ExtractGeneratedConstString(manifest, "Json");
        Assert.Contains("\"name\":\"Data\"", json);
        Assert.Contains("\"rustType\":\"[u8; 16]\"", json);
        Assert.Contains("\"typeTag\":17", json);
    }

    [Theory]
    [InlineData("public TextureAsset[] Icons;", "Icons", "Acacia.Engine.Rendering.TextureAsset[]")]
    [InlineData(
        "public System.Collections.Generic.List<TextureAsset> IconList;",
        "IconList",
        "System.Collections.Generic.List<Acacia.Engine.Rendering.TextureAsset>"
    )]
    [InlineData(
        "public System.Collections.Generic.Dictionary<string, TextureAsset> IconMap;",
        "IconMap",
        "System.Collections.Generic.Dictionary<System.String, Acacia.Engine.Rendering.TextureAsset>"
    )]
    [InlineData(
        "public System.Collections.Generic.Dictionary<TextureAsset, int> IconKeys;",
        "IconKeys",
        "System.Collections.Generic.Dictionary<Acacia.Engine.Rendering.TextureAsset, System.Int32>"
    )]
    [InlineData(
        "public System.Collections.Generic.HashSet<TextureAsset> IconSet;",
        "IconSet",
        "System.Collections.Generic.HashSet<Acacia.Engine.Rendering.TextureAsset>"
    )]
    public void NativeField_BareAssetInCollection_ReportsSingleAcaser001(
        string fieldDeclaration,
        string fieldName,
        string expectedType
    )
    {
        string source =
            AssetFieldStubs
            + $@"
class Hero : AcaciaScript
{{
    {fieldDeclaration}
}}
";
        var diagnostics = RunGeneratorErrors(source);
        Diagnostic diagnostic = Assert.Single(diagnostics);
        Assert.Equal("ACASER001", diagnostic.Id);
        Assert.Equal(
            $"Field '{fieldName}' on 'Hero' uses '{expectedType}', which the ECS data layer cannot store: "
                + "it is not a fixed or dynamic ECS field type; mark it [NonSerialized] to leave it out",
            diagnostic.GetMessage()
        );
    }

    [Fact]
    public void NativeField_SerializableStructWithBareAsset_ReportsSingleAcacia009()
    {
        string source =
            AssetFieldStubs
            + @"
[System.Serializable]
public struct Wrapper
{
    public TextureAsset Icon;
}
class Hero : AcaciaScript
{
    public Wrapper Wrap;
}
";
        var diagnostics = RunGeneratorErrors(source);
        Diagnostic diagnostic = Assert.Single(diagnostics);
        Assert.Equal("ACACIA009", diagnostic.Id);
        Assert.Equal(
            "Native aggregate 'Wrap' is invalid: aggregate path 'Wrap.Icon' has unsupported ECS leaf type "
                + "'Acacia.Engine.Rendering.TextureAsset'",
            diagnostic.GetMessage()
        );
    }

    [Fact]
    public void NativeField_SerializableClassWithBareAsset_ReportsSingleAcacia009()
    {
        string source =
            AssetFieldStubs
            + @"
[System.Serializable]
public class Wrapper
{
    public TextureAsset Icon;
}
class Hero : AcaciaScript
{
    public Wrapper Wrap;
}
";
        var diagnostics = RunGeneratorErrors(source);
        Diagnostic diagnostic = Assert.Single(diagnostics);
        Assert.Equal("ACACIA009", diagnostic.Id);
        Assert.Equal(
            "Native aggregate 'Wrap' is invalid: aggregate path 'Wrap.Icon' has unsupported ECS leaf type "
                + "'Acacia.Engine.Rendering.TextureAsset'",
            diagnostic.GetMessage()
        );
    }

    [Fact]
    public void FixedField_Enum_IsUnderlyingTypeSlotInManifest()
    {
        string source =
            FieldStubs
            + @"
enum MyState { Idle, Running, Jumping }
partial class EnumScript : AcaciaScript
{
    public MyState State;
}
";
        // An enum occupies its underlying-type slot (int → i32, tag 1) in the blob.
        string? manifest = RunGeneratorAndGetSource(source, "GeneratedEcsFieldManifest.g.cs");
        Assert.NotNull(manifest);
        string json = SourceGeneratorTests.ExtractGeneratedConstString(manifest, "Json");
        Assert.Contains("State", json);
        Assert.Contains("\"rustType\":\"i32\"", json);
    }

    [Fact]
    public void NativeField_EnumField_NoDiagnostic()
    {
        string source =
            FieldStubs
            + @"
enum MyState { Idle, Running }
partial class EnumScript : AcaciaScript
{
    public MyState State;
}
";
        var diagnostics = RunGeneratorForUnsupportedFields(source);
        Assert.Empty(diagnostics);
    }

    [Fact]
    public void FixedField_SerializeFieldPrivate_InManifest()
    {
        string source =
            FieldStubs
            + @"
partial class PrivateFieldScript : AcaciaScript
{
    [SerializeField] private int _hp;
}
";
        // A [SerializeField] private value field is a fixed field like any other.
        string? manifest = RunGeneratorAndGetSource(source, "GeneratedEcsFieldManifest.g.cs");
        Assert.NotNull(manifest);
        Assert.Contains("_hp", manifest);
    }

    [Fact]
    public void NativeField_PrivateSerializedFieldOnNonPartialClass_IsSerialized()
    {
        string source =
            FieldStubs
            + @"
class PlainPrivateFieldScript : AcaciaScript
{
    [SerializeField] private int _hp;
}
";
        // Nothing is generated inside a script class, so it does not have to be partial.
        Assert.Empty(RunGeneratorErrors(source));
        string? manifest = RunGeneratorAndGetSource(source, "GeneratedEcsFieldManifest.g.cs");
        Assert.NotNull(manifest);
        Assert.Contains("_hp", manifest);
    }

    [Fact]
    public void FixedField_NonSerialized_ExcludedFromManifestEntirely()
    {
        string source =
            FieldStubs
            + @"
partial class ExcludedScript : AcaciaScript
{
    public float Speed;
    [System.NonSerialized] public int Temp;
}
";
        string? manifest = RunGeneratorAndGetSource(source, "GeneratedEcsFieldManifest.g.cs");
        Assert.NotNull(manifest);
        Assert.Contains("Speed", manifest);
        Assert.DoesNotContain("Temp", manifest);
    }

    [Fact]
    public void NativeField_SupportedDynamicField_NoDiagnostic()
    {
        string source =
            FieldStubs
            + @"
partial class SafeScript : AcaciaScript
{
    public float Speed;
    public string Label;
}
";
        var diagnostics = RunGeneratorForUnsupportedFields(source);
        Assert.Empty(diagnostics);
    }

    [Fact]
    public void FixedField_AssetRef_IsSixteenByteBlobSlot()
    {
        string source =
            FieldStubs
            + @"
partial class AssetSpawner : AcaciaScript
{
    [SerializeField] private AssetRef<NodeAsset> _node_asset;
}
";
        var diagnostics = RunGeneratorForUnsupportedFields(source);
        Assert.Empty(diagnostics);

        // An AssetRef<T> is a 16-byte GUID fixed slot (tag 17) in the ECS field blob.
        string? manifest = RunGeneratorAndGetSource(source, "GeneratedEcsFieldManifest.g.cs");
        Assert.NotNull(manifest);
        string json = SourceGeneratorTests.ExtractGeneratedConstString(manifest, "Json");
        Assert.Contains("_node_asset", json);
        Assert.Contains("[u8; 16]", json);
        Assert.Contains("\"typeTag\":17", json);
    }

    [Fact]
    public void DescriptorManifest_AssetRefField_EmitsAssetRefMetadata()
    {
        string source =
            FieldStubs
            + @"
partial class AssetSpawner : AcaciaScript
{
    [SerializeField] private AssetRef<NodeAsset> _node_asset;
}
";
        string? generated = RunGeneratorAndGetSource(source, "GeneratedDescriptorManifest.g.cs");
        Assert.NotNull(generated);
        Assert.Contains("assetRef", generated);
        Assert.Contains("asset_type", generated);
        Assert.Contains("Node", generated);
    }
}
