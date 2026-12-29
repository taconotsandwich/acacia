using System.Collections.Immutable;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Rendering;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Covers type-driven REFERENCE handling for script fields: a <c>Node</c> world
/// reference, a component-typed (<c>Camera3D</c>) world reference, and a bare
/// <c>NodeAsset</c> library reference.
///
/// Node, component, and <c>AssetRef&lt;T&gt;</c> references are RUST-VISIBLE fixed
/// fields woven into the ECS field blob: each occupies a 16-byte GUID slot (tag 18 for
/// node/component, 17 for asset) that is the AUTHORITATIVE storage, so the native
/// instantiate pass remaps a stored authoring NodeId to a freshly-spawned node's id and
/// the value survives an ALC hot-reload in native storage. Because the blob owns them,
/// the script's reload tree does not carry node/component references; carrying them
/// would fight the blob on reload. A bare <c>Asset</c> field (an <c>Asset</c> subtype
/// instead of <c>AssetRef&lt;T&gt;</c>) is NOT a fixed field: the generator refuses it
/// with ACASER001 pointing at <c>AssetRef&lt;T&gt;</c>, while the script reload codec
/// handles bare asset fields by AssetId.
/// </summary>
public class ReferenceFieldSerializationTests
{
    // Compile-only stubs (no resolver bodies needed) for diagnostic + codegen tests.
    private const string DiagnosticStubs =
        @"
using Acacia.Engine;
namespace Acacia.Engine
{
    public readonly struct Entity {}
    public abstract class Component
    {
        public Entity Entity { get; set; }
        public bool IsAlive => true;
        public Node Node => default!;
        public bool TryGet<T>(out T? c) where T : Component { c = null; return false; }
    }
    public abstract class Component3D : Component {}
    public abstract class AcaciaScript : Component {}
    namespace Rendering3D
    {
        public sealed class Camera3D : Component3D {}
    }
    public readonly record struct NodeId(System.Guid Value);
    public sealed class Node { public NodeId Id => default; public bool IsAlive => true; }
    public readonly record struct AssetId(System.Guid Value);
    public abstract class Asset { public AssetId Id { get; init; } }
    public abstract class AcaciaDataAsset : Asset {}
    public sealed class NodeAsset : Asset {}
    public readonly record struct AssetRef<T>(AssetId Id) where T : Asset
    {
        public static AssetRef<T> Empty => default;
        public static AssetRef<T> From(System.Guid value) => default;
    }
    public sealed class SerializeFieldAttribute : System.Attribute { }
}
";

    private static MetadataReference[] CoreReferences()
    {
        var runtimeDir = System.IO.Path.GetDirectoryName(typeof(object).Assembly.Location)!;
        return new[]
        {
            MetadataReference.CreateFromFile(typeof(object).Assembly.Location),
            MetadataReference.CreateFromFile(System.IO.Path.Combine(runtimeDir, "System.Runtime.dll")),
            MetadataReference.CreateFromFile(System.IO.Path.Combine(runtimeDir, "System.Collections.dll")),
        };
    }

    private static ImmutableArray<Diagnostic> RunForUnsupportedFields(string source)
    {
        var tree = CSharpSyntaxTree.ParseText(source);
        var compilation = CSharpCompilation.Create(
            "Acacia.Engine",
            new[] { tree },
            CoreReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );

        var generator = new BehaviourRegistrationGenerator();
        GeneratorDriver driver = CSharpGeneratorDriver.Create(generator);
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out _);
        return driver.GetRunResult().Diagnostics.Where(d => d.Id == "ACASER001").ToImmutableArray();
    }

    private static string? RunAndGetSource(string source, string fileName)
    {
        var tree = CSharpSyntaxTree.ParseText(source);
        var compilation = CSharpCompilation.Create(
            "Acacia.Engine",
            new[] { tree },
            CoreReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );

        var generator = new BehaviourRegistrationGenerator();
        GeneratorDriver driver = CSharpGeneratorDriver.Create(generator);
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out _);

        foreach (var generated in driver.GetRunResult().Results[0].GeneratedSources)
        {
            if (generated.HintName == fileName)
                return generated.SourceText.ToString();
        }
        return null;
    }

    private const string RefScript =
        @"
partial class RefHolder : Acacia.Engine.AcaciaScript
{
    public Acacia.Engine.Node TargetNode;
    public Acacia.Engine.Rendering3D.Camera3D TargetCamera;
    public Acacia.Engine.NodeAsset NodeAsset;
}
";

    // ---- Diagnostic: Node and Component refs pass; a bare Asset raises ACASER001 ----

    [Fact]
    public void NodeAndComponentAndAssetFields_ReportAcaser001OnlyForBareAsset()
    {
        var diagnostics = RunForUnsupportedFields(DiagnosticStubs + RefScript);
        Diagnostic diagnostic = Assert.Single(diagnostics);
        Assert.Equal(
            "Field 'NodeAsset' on 'RefHolder' uses 'Acacia.Engine.NodeAsset', "
                + "which the ECS data layer cannot store: a script holds an asset by its ID; "
                + "use AssetRef<NodeAsset>, or mark it [NonSerialized] to leave it out",
            diagnostic.GetMessage()
        );
    }

    [Fact]
    public void NodeField_ProducesNoAcaser001()
    {
        string src =
            DiagnosticStubs
            + @"
partial class NodeHolder : Acacia.Engine.AcaciaScript
{
    public Acacia.Engine.Node Target;
}
";
        Assert.Empty(RunForUnsupportedFields(src));
    }

    [Fact]
    public void ComponentField_ProducesNoAcaser001()
    {
        string src =
            DiagnosticStubs
            + @"
partial class CameraHolder : Acacia.Engine.AcaciaScript
{
    public Acacia.Engine.Rendering3D.Camera3D Cam;
}
";
        Assert.Empty(RunForUnsupportedFields(src));
    }

    [Fact]
    public void BareAssetField_ReportsAcaser001()
    {
        string src =
            DiagnosticStubs
            + @"
partial class AssetHolder : Acacia.Engine.AcaciaScript
{
    public Acacia.Engine.NodeAsset NodeAsset;
}
";
        Diagnostic diagnostic = Assert.Single(RunForUnsupportedFields(src));
        Assert.Equal(
            "Field 'NodeAsset' on 'AssetHolder' uses 'Acacia.Engine.NodeAsset', "
                + "which the ECS data layer cannot store: a script holds an asset by its ID; "
                + "use AssetRef<NodeAsset>, or mark it [NonSerialized] to leave it out",
            diagnostic.GetMessage()
        );
    }

    // ---- Reload tree: node/component refs are blob-authoritative (left out of the
    //      script's tree); the bare asset ref stays in it. ----

    [Fact]
    public void ReloadTree_HoldsTheBareAssetButNotTheBlobAuthoritativeReferences()
    {
        Dictionary<string, object> table = TreeSerializer.WriteTable(new ReloadReferenceHolder());

        Assert.Equal(new[] { "icon" }, table.Keys);
    }

    [Fact]
    public void ReloadTree_BareAssetWritesItsAssetId()
    {
        var id = AssetId.New();
        var holder = new ReloadReferenceHolder { Icon = new TextureAsset(id, handle: 1) };

        Dictionary<string, object> table = TreeSerializer.WriteTable(holder);

        Assert.Equal(id.ToString(), table["icon"]);
    }

    [Fact]
    public void ReloadTree_UnsetBareAssetReadsBackAsNull()
    {
        var holder = new ReloadReferenceHolder();
        Dictionary<string, object> table = TreeSerializer.WriteTable(holder);
        holder.Icon = new TextureAsset(AssetId.New(), handle: 1);

        TreeSerializer.ReadInto(ref holder, table, TreeLoadMode.Lenient);

        Assert.Equal(string.Empty, table["icon"]);
        Assert.Null(holder.Icon);
    }

    [Fact]
    public void ReloadTree_DanglingBareAssetReadsBackAsNull()
    {
        var holder = new ReloadReferenceHolder { Icon = new TextureAsset(AssetId.New(), handle: 1) };
        Dictionary<string, object> table = TreeSerializer.WriteTable(holder);

        TreeSerializer.ReadInto(ref holder, table, TreeLoadMode.Lenient);

        Assert.Null(holder.Icon);
    }

    [Fact]
    public void DescriptorManifest_ReferenceFields_EmitSensibleKinds()
    {
        string? generated = RunAndGetSource(DiagnosticStubs + RefScript, "GeneratedDescriptorManifest.g.cs");
        Assert.NotNull(generated);
        Assert.Contains("entityRef", generated);
        Assert.DoesNotContain("nodeRef", generated);
        Assert.Contains("componentRef", generated);
        Assert.Contains("component_type", generated);
        Assert.Contains("acacia.render3d.Camera3D", generated);
        Assert.Contains("NodeAsset", generated);
    }

    [Fact]
    public void EcsFieldManifest_NodeAndComponentRefs_AreFixedFieldsWithNodeRefTag()
    {
        // Node/component world references are now Rust-visible fixed fields: they
        // appear in the native ECS field manifest as a 16-byte UUID with the
        // node-ref tag (18) so the instantiate pass can remap their stored NodeId.
        string? generated = RunAndGetSource(DiagnosticStubs + RefScript, "GeneratedEcsFieldManifest.g.cs");
        Assert.NotNull(generated);
        string json = SourceGeneratorTests.ExtractGeneratedConstString(generated, "Json");
        Assert.Contains("TargetNode", json);
        Assert.Contains("TargetCamera", json);
        // Both ref fields carry rustType [u8; 16] and typeTag 18.
        Assert.Contains("[u8; 16]", json);
        Assert.Contains("\"typeTag\":18", json);
        // The bare-asset reference stays on the opaque path (no native field entry).
        Assert.DoesNotContain("NodeAsset", generated);
    }
}
