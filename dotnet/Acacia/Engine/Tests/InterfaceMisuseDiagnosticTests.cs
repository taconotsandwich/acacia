using System.Collections.Immutable;
using System.Linq;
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

        var references = new[]
        {
            MetadataReference.CreateFromFile(typeof(object).Assembly.Location),
        };

        CSharpCompilation compilation = CSharpCompilation.Create(
            "TestAssembly",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        var generator = new BehaviourRegistrationGenerator();
        GeneratorDriver driver = CSharpGeneratorDriver.Create(generator);
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out _);

        return driver.GetRunResult().Diagnostics
            .Where(d => d.Id == "ACACIA001")
            .ToImmutableArray();
    }

    // Stub declarations shared by all tests. The using directive must come
    // before the namespace block to avoid CS1529 in the synthetic compilation.
    private const string Stubs = @"
using Acacia.Engine;
namespace Acacia.Engine
{
    public readonly struct EntityRef {}
    public abstract class Component { public EntityRef Entity { get; set; } }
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
private const string FieldStubs = Stubs + @"
namespace Acacia.Engine
{
    public sealed class SerializeFieldAttribute : System.Attribute { }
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
            "TestAssembly",
            new[] { tree },
            GetCoreReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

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

    private static ImmutableArray<Diagnostic> RunGeneratorForAcacia002(string source)
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText(source);

        CSharpCompilation compilation = CSharpCompilation.Create(
            "TestAssembly",
            new[] { tree },
            GetCoreReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        var generator = new BehaviourRegistrationGenerator();
        GeneratorDriver driver = CSharpGeneratorDriver.Create(generator);
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out _);

        return driver.GetRunResult().Diagnostics
            .Where(d => d.Id == "ACACIA002")
            .ToImmutableArray();
    }

    private static ImmutableArray<Diagnostic> RunGeneratorForAcacia004(string source)
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText(source);

        CSharpCompilation compilation = CSharpCompilation.Create(
            "TestAssembly",
            new[] { tree },
            GetCoreReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        var generator = new BehaviourRegistrationGenerator();
        GeneratorDriver driver = CSharpGeneratorDriver.Create(generator);
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out _);

        return driver.GetRunResult().Diagnostics
            .Where(d => d.Id == "ACACIA004")
            .ToImmutableArray();
    }

    private static ImmutableArray<Diagnostic> RunGeneratorForAcacia005(string source)
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText(source);

        CSharpCompilation compilation = CSharpCompilation.Create(
            "TestAssembly",
            new[] { tree },
            GetCoreReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        var generator = new BehaviourRegistrationGenerator();
        GeneratorDriver driver = CSharpGeneratorDriver.Create(generator);
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out _);

        return driver.GetRunResult().Diagnostics
            .Where(d => d.Id == "ACACIA005")
            .ToImmutableArray();
    }

    [Fact]
    public void AcaciaScriptSubclass_WithIUpdate_NoDiagnostic()
    {
        string source = Stubs + @"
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
        string source = Stubs + @"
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
        string source = Stubs + @"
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
        string source = Stubs + @"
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
        string source = Stubs + @"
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
        string source = Stubs + @"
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
        string source = Stubs + @"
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
        string source = Stubs + @"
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
    public void ScriptSync_WithNoPublicFields_EmitsEmptyRegisterAll()
    {
        string source = FieldStubs + @"
class SimpleScript : AcaciaScript, IUpdate
{
    private int _hidden;
    public void Update() {}
}
";
        string? generated = RunGeneratorAndGetSource(source, "ScriptSync.g.cs");
        Assert.NotNull(generated);
        Assert.Contains("internal static void RegisterAll()", generated);
        Assert.DoesNotContain("SyncRegistry.Register", generated);
    }

    [Fact]
    public void FixedFields_PublicWithoutAttribute_CollectedInManifest_NotSynced()
    {
        string source = FieldStubs + @"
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

        // Being woven into blob-backed properties, they get no overlay struct and no
        // per-type sync registration: the ECS blob is authoritative, not a sync copy.
        string? sync = RunGeneratorAndGetSource(source, "ScriptSync.g.cs");
        Assert.NotNull(sync);
        Assert.DoesNotContain("PlayerControllerFields", sync);
        Assert.DoesNotContain("SyncRegistry.Register", sync);
    }

    [Fact]
    public void FixedField_Bool_IsOneByteSlotInManifest_NotSynced()
    {
        string source = FieldStubs + @"
partial class ToggleScript : AcaciaScript
{
    public bool IsActive;
}
";
        // A bool occupies a 1-byte (u8) fixed slot in the ECS field blob (the JSON
        // is embedded as a verbatim C# string, so quotes appear doubled).
        string? manifest = RunGeneratorAndGetSource(source, "GeneratedEcsFieldManifest.g.cs");
        Assert.NotNull(manifest);
        Assert.Contains("IsActive", manifest);
        Assert.Contains("\"\"rustType\"\":\"\"u8\"\"", manifest);
        Assert.Contains("\"\"size\"\":1", manifest);

        // Woven, not copy-synced: no overlay struct, no marshaling closure.
        string? sync = RunGeneratorAndGetSource(source, "ScriptSync.g.cs");
        Assert.NotNull(sync);
        Assert.DoesNotContain("ToggleScriptFields", sync);
        Assert.DoesNotContain("SyncRegistry.Register", sync);
    }

    [Fact]
    public void FixedField_NonSerialized_ExcludedFromManifest()
    {
        string source = FieldStubs + @"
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
    public void ScriptSync_UnsupportedSerializedField_ReportsAcacia002()
    {
        string source = FieldStubs + @"
class BadScript : AcaciaScript
{
    public object BadField;
}
";
        var diagnostics = RunGeneratorForAcacia002(source);
        Assert.Single(diagnostics);
        Assert.Equal("ACACIA002", diagnostics[0].Id);
        Assert.Contains("BadField", diagnostics[0].GetMessage());
        Assert.Contains("[NonSerialized]", diagnostics[0].GetMessage());
    }

    [Fact]
    public void FixedField_Enum_IsUnderlyingTypeSlotInManifest_NotSynced()
    {
        string source = FieldStubs + @"
enum MyState { Idle, Running, Jumping }
partial class EnumScript : AcaciaScript
{
    public MyState State;
}
";
        // An enum occupies its underlying-type slot (int → i32, tag 1) in the blob.
        string? manifest = RunGeneratorAndGetSource(source, "GeneratedEcsFieldManifest.g.cs");
        Assert.NotNull(manifest);
        Assert.Contains("State", manifest);
        Assert.Contains("\"\"rustType\"\":\"\"i32\"\"", manifest);

        // Woven, not copy-synced.
        string? sync = RunGeneratorAndGetSource(source, "ScriptSync.g.cs");
        Assert.NotNull(sync);
        Assert.DoesNotContain("EnumScriptFields", sync);
        Assert.DoesNotContain("SyncRegistry.Register", sync);
    }

    [Fact]
    public void ScriptSync_EnumField_NoDiagnostic()
    {
        string source = FieldStubs + @"
enum MyState { Idle, Running }
partial class EnumScript : AcaciaScript
{
    public MyState State;
}
";
        var diagnostics = RunGeneratorForAcacia002(source);
        Assert.Empty(diagnostics);
    }

    [Fact]
    public void FixedField_SerializeFieldPrivate_InManifest_AccessorsEmitted()
    {
        string source = FieldStubs + @"
partial class PrivateFieldScript : AcaciaScript
{
    [SerializeField] private int _hp;
}
";
        // A [SerializeField] private value field is a fixed field like any other.
        string? manifest = RunGeneratorAndGetSource(source, "GeneratedEcsFieldManifest.g.cs");
        Assert.NotNull(manifest);
        Assert.Contains("_hp", manifest);

        // Woven: no overlay struct, no per-type sync registration.
        string? sync = RunGeneratorAndGetSource(source, "ScriptSync.g.cs");
        Assert.NotNull(sync);
        Assert.DoesNotContain("PrivateFieldScriptFields", sync);
        Assert.DoesNotContain("SyncRegistry.Register", sync);

        // The field accessors are still emitted: the weaver rewrites in-class field
        // reads/writes of a private serialized field through them.
        string? accessors = RunGeneratorAndGetSource(source, "ScriptFieldAccessors.g.cs");
        Assert.NotNull(accessors);
        Assert.Contains("partial class PrivateFieldScript", accessors);
        Assert.Contains("internal int __acacia_get__hp() => _hp;", accessors);
        Assert.Contains("internal void __acacia_set__hp(int value) => _hp = value;", accessors);
    }

    [Fact]
    public void ScriptSync_PrivateSerializedFieldOnNonPartialClass_ReportsAcacia004()
    {
        string source = FieldStubs + @"
class BadPrivateFieldScript : AcaciaScript
{
    [SerializeField] private int _hp;
}
";
        var diagnostics = RunGeneratorForAcacia004(source);
        Assert.Single(diagnostics);
        Assert.Equal("ACACIA004", diagnostics[0].Id);
        Assert.Contains("BadPrivateFieldScript", diagnostics[0].GetMessage());
        Assert.Contains("_hp", diagnostics[0].GetMessage());
    }

    [Fact]
    public void FixedField_NonSerialized_ExcludedFromManifestEntirely()
    {
        string source = FieldStubs + @"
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
    public void ScriptSync_SupportedDynamicField_NoDiagnostic()
    {
        string source = FieldStubs + @"
partial class SafeScript : AcaciaScript
{
    public float Speed;
    public string Label;
}
";
        var diagnostics = RunGeneratorForAcacia002(source);
        Assert.Empty(diagnostics);
    }

    [Fact]
    public void ScriptSync_SupportedDynamicField_UsesDynamicRuntimeSurface()
    {
        // A Dictionary<K,V> of supported scalars is not woven (unlike a string, array,
        // or List<T>, which now live in native DynamicScriptFields), so it still syncs
        // through the dynamic runtime surface.
        string source = FieldStubs + @"
partial class DynamicScript : AcaciaScript
{
    public string Label;
    public System.Collections.Generic.Dictionary<string, int> Scores = new();
}
";
        string? generated = RunGeneratorAndGetSource(source, "ScriptSync.g.cs");
        Assert.NotNull(generated);
        Assert.Contains("SyncRegistry.Register", generated);
        Assert.Contains("ScriptRuntime.SetDynamicField", generated);
        Assert.Contains("ScriptRuntime.TryGetDynamicField", generated);
        Assert.Contains("DynamicFieldEncoding.Binary", generated);
        Assert.DoesNotContain("internal struct DynamicScriptFields", generated);
    }

    [Fact]
    public void FixedField_AssetRef_IsSixteenByteBlobSlot_NotSynced()
    {
        string source = FieldStubs + @"
partial class AssetSpawner : AcaciaScript
{
    [SerializeField] private AssetRef<NodeAsset> _node_asset;
}
";
        var diagnostics = RunGeneratorForAcacia002(source);
        Assert.Empty(diagnostics);

        // An AssetRef<T> is a 16-byte GUID fixed slot (tag 17) in the ECS field blob.
        string? manifest = RunGeneratorAndGetSource(source, "GeneratedEcsFieldManifest.g.cs");
        Assert.NotNull(manifest);
        Assert.Contains("_node_asset", manifest);
        Assert.Contains("[u8; 16]", manifest);
        Assert.Contains("\"\"typeTag\"\":17", manifest);

        // Woven into a blob-backed property, the reference no longer generates the
        // ScriptAssetRefBlob helper, an overlay struct, a sync registration, or any
        // dynamic-field surface: the blob GUID slot is authoritative.
        string? sync = RunGeneratorAndGetSource(source, "ScriptSync.g.cs");
        Assert.NotNull(sync);
        Assert.DoesNotContain("ScriptAssetRefBlob", sync);
        Assert.DoesNotContain("AssetSpawnerFields", sync);
        Assert.DoesNotContain("SyncRegistry.Register", sync);
        Assert.DoesNotContain("ScriptRuntime.SetDynamicField", sync);

        string? accessors = RunGeneratorAndGetSource(source, "ScriptFieldAccessors.g.cs");
        Assert.NotNull(accessors);
        Assert.Contains("partial class AssetSpawner", accessors);
        Assert.Contains("internal global::Acacia.Engine.AssetRef<global::Acacia.Engine.NodeAsset> __acacia_get__node_asset() => _node_asset;", accessors);
        Assert.Contains("internal void __acacia_set__node_asset(global::Acacia.Engine.AssetRef<global::Acacia.Engine.NodeAsset> value) => _node_asset = value;", accessors);
    }

    [Fact]
    public void DescriptorManifest_AssetRefField_EmitsAssetRefMetadata()
    {
        string source = FieldStubs + @"
partial class AssetSpawner : AcaciaScript
{
    [SerializeField] private AssetRef<NodeAsset> _node_asset;
}
";
        string? generated = RunGeneratorAndGetSource(source, "GeneratedDescriptorManifest.g.cs");
        Assert.NotNull(generated);
        Assert.Contains("AssetRef", generated);
        Assert.Contains("Node", generated);
        Assert.Contains("assetRef", generated);
    }

}
