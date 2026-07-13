using System;
using System.IO;
using System.Linq;
using System.Collections.Immutable;
using System.Reflection;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.Emit;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Covers type-driven REFERENCE handling for script fields: a <c>Node</c> world
/// reference, a component-typed (<c>Camera3D</c>) world reference, and a bare
/// <c>NodeAsset</c> library reference.
///
/// Node, component, and <c>AssetRef&lt;T&gt;</c> references are now RUST-VISIBLE fixed
/// fields woven into the ECS field blob: each occupies a 16-byte GUID slot (tag 18 for
/// node/component, 17 for asset) that is the AUTHORITATIVE storage, so the native
/// instantiate pass remaps a stored authoring NodeId to a freshly-spawned node's id and
/// the value survives an ALC hot-reload in native storage. Because the blob owns them,
/// the managed AOT serializer no longer persists node/component references — persisting
/// them would fight the blob on reload. A bare <c>NodeAsset</c> reference (an
/// <c>Asset</c> subtype, not an <c>AssetRef&lt;T&gt;</c>) is NOT a fixed field: it stays
/// on the opaque managed serializer path, keyed by its stable AssetId, with no native
/// field tag. None of the three raise ACACIA002.
/// </summary>
public class ReferenceFieldSerializationTests
{
    // A self-contained engine surface sufficient for the generator to classify and the
    // generated serializer to compile AND run. The resolvers (World.TryGetNode,
    // Assets.TryGetLoaded) read from in-memory registries so resolution is testable
    // without the native runtime.
    private const string RuntimeStubs = @"
using System;
using System.Collections.Generic;
namespace Acacia.Engine
{
    public sealed class SerializeFieldAttribute : Attribute { }

    public readonly record struct NodeId(Guid Value)
    {
        public override string ToString() => Value.ToString();
    }

    public readonly record struct AssetId(Guid Value)
    {
        public bool IsEmpty => Value == Guid.Empty;
        public static AssetId Empty => default;
        public static AssetId From(Guid value) => new(value);
        public static AssetId Parse(string value)
        {
            if (string.IsNullOrWhiteSpace(value)) throw new FormatException();
            var guid = Guid.Parse(value);
            if (guid == Guid.Empty) throw new FormatException();
            return new AssetId(guid);
        }
        public override string ToString() => IsEmpty ? string.Empty : Value.ToString();
    }

    public readonly record struct AssetRef<T>(AssetId Id) where T : Asset
    {
        public bool IsEmpty => Id.IsEmpty;
        public static AssetRef<T> Empty => default;
        public static AssetRef<T> From(AssetId id) => new(id);
        public static AssetRef<T> From(Guid value) => new(AssetId.From(value));
    }

    public readonly struct EntityRef { }

    public abstract class Component
    {
        public Guid OwnerId;
        public bool Alive = true;
        public bool IsAlive => Alive;
        public Node Node => new Node { Id = new NodeId(OwnerId), Alive = Alive };
    }

    public abstract class Component3D : Component { }

    public abstract class AcaciaScript : Component { }

    public sealed class Camera3D : Component3D { }

    public sealed class Node
    {
        public NodeId Id;
        public bool Alive = true;
        public bool IsAlive => Alive;
        public bool TryGet<T>(out T? component) where T : Component
        {
            component = NodeRegistry.GetComponent(Id.Value) as T;
            return component != null;
        }
    }

    public abstract class Asset { public AssetId Id { get; set; } }
    public abstract class AcaciaData : Asset { }
    public sealed class NodeAsset : Asset { }

    // Test resolver registries that stand in for the native world / asset server.
    public static class NodeRegistry
    {
        private static readonly Dictionary<Guid, Node> Nodes = new();
        private static readonly Dictionary<Guid, Component> Components = new();
        public static void Reset() { Nodes.Clear(); Components.Clear(); }
        public static void AddNode(Node n) => Nodes[n.Id.Value] = n;
        public static void AddComponent(Guid ownerId, Component c) => Components[ownerId] = c;
        public static bool TryGetNode(Guid id, out Node? n) => Nodes.TryGetValue(id, out n);
        public static Component? GetComponent(Guid ownerId) =>
            Components.TryGetValue(ownerId, out var c) ? c : null;
    }

    public static class AssetRegistry
    {
        private static readonly Dictionary<Guid, Asset> Loaded = new();
        public static void Reset() => Loaded.Clear();
        public static void Add(Asset a) => Loaded[a.Id.Value] = a;
        public static bool TryGet(Guid id, out Asset? a) => Loaded.TryGetValue(id, out a);
    }

    public static class World
    {
        public static bool TryGetNode(NodeId id, out Node? node) =>
            NodeRegistry.TryGetNode(id.Value, out node);
    }

    public static class Assets
    {
        public static bool TryGetLoaded<T>(AssetRef<T> asset, out T? value) where T : Asset
        {
            value = null;
            if (asset.IsEmpty) return false;
            if (AssetRegistry.TryGet(asset.Id.Value, out var a) && a is T t) { value = t; return true; }
            return false;
        }
    }

    // Minimal host the generated GeneratedScriptSerializer.Register() binds into.
    public static class ScriptSerializer
    {
        public static void RegisterGeneratedModule(
            string moduleName,
            System.Collections.Generic.IReadOnlyList<string> ownedTypeNames,
            System.Collections.Generic.IReadOnlyDictionary<string, string> acceptedTypeAliases,
            System.Action<AcaciaScript, System.IO.BinaryWriter> serialize,
            System.Action<AcaciaScript, System.IO.BinaryReader, int> deserialize,
            System.Func<AcaciaScript, string?> typeName) { }
    }
}
";

    // Compile-only stubs (no resolver bodies needed) for diagnostic + codegen tests.
    private const string DiagnosticStubs = @"
using Acacia.Engine;
namespace Acacia.Engine
{
    public readonly struct EntityRef {}
    public abstract class Component { public EntityRef Entity { get; set; } public bool IsAlive => true; public Node Node => default!; public bool TryGet<T>(out T? c) where T : Component { c = null; return false; } }
    public abstract class Component3D : Component {}
    public abstract class AcaciaScript : Component {}
    public sealed class Camera3D : Component3D {}
    public readonly record struct NodeId(System.Guid Value);
    public sealed class Node { public NodeId Id => default; public bool IsAlive => true; }
    public readonly record struct AssetId(System.Guid Value);
    public abstract class Asset { public AssetId Id { get; init; } }
    public abstract class AcaciaData : Asset {}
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

    private static MetadataReference[] PlatformReferences()
    {
        string? tpa = (string?)AppContext.GetData("TRUSTED_PLATFORM_ASSEMBLIES");
        Assert.False(string.IsNullOrWhiteSpace(tpa));
        return tpa!.Split(System.IO.Path.PathSeparator)
            .Select(p => (MetadataReference)MetadataReference.CreateFromFile(p))
            .ToArray();
    }

    private static ImmutableArray<Diagnostic> RunForAcacia002(string source)
    {
        var tree = CSharpSyntaxTree.ParseText(source);
        var compilation = CSharpCompilation.Create(
            "Acacia.Engine",
            new[] { tree },
            CoreReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        var generator = new BehaviourRegistrationGenerator();
        GeneratorDriver driver = CSharpGeneratorDriver.Create(generator);
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out _);
        return driver.GetRunResult().Diagnostics.Where(d => d.Id == "ACACIA002").ToImmutableArray();
    }

    private static string? RunAndGetSource(string source, string fileName)
    {
        var tree = CSharpSyntaxTree.ParseText(source);
        var compilation = CSharpCompilation.Create(
            "Acacia.Engine",
            new[] { tree },
            CoreReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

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

    private const string RefScript = @"
partial class RefHolder : Acacia.Engine.AcaciaScript
{
    public Acacia.Engine.Node TargetNode;
    public Acacia.Engine.Camera3D TargetCamera;
    public Acacia.Engine.NodeAsset NodeAsset;
}
";

    // ---- Diagnostic: the three reference categories must not raise ACACIA002 ----

    [Fact]
    public void NodeAndComponentAndAssetFields_ProduceNoAcacia002()
    {
        var diagnostics = RunForAcacia002(DiagnosticStubs + RefScript);
        Assert.Empty(diagnostics);
    }

    [Fact]
    public void NodeField_ProducesNoAcacia002()
    {
        string src = DiagnosticStubs + @"
partial class NodeHolder : Acacia.Engine.AcaciaScript
{
    public Acacia.Engine.Node Target;
}
";
        Assert.Empty(RunForAcacia002(src));
    }

    [Fact]
    public void ComponentField_ProducesNoAcacia002()
    {
        string src = DiagnosticStubs + @"
partial class CameraHolder : Acacia.Engine.AcaciaScript
{
    public Acacia.Engine.Camera3D Cam;
}
";
        Assert.Empty(RunForAcacia002(src));
    }

    [Fact]
    public void BareAssetField_ProducesNoAcacia002()
    {
        string src = DiagnosticStubs + @"
partial class AssetHolder : Acacia.Engine.AcaciaScript
{
    public Acacia.Engine.NodeAsset NodeAsset;
}
";
        Assert.Empty(RunForAcacia002(src));
    }

    // ---- Codegen: node/component refs are blob-authoritative (excluded from the
    //      managed serializer); the bare asset ref stays on the managed path. ----

    [Fact]
    public void Serializer_NodeAndComponentRefs_ExcludedAsBlobAuthoritative()
    {
        string? generated = RunAndGetSource(DiagnosticStubs + RefScript, "ScriptSerializer.g.cs");
        Assert.NotNull(generated);
        // Node and component world references are woven into the ECS field blob and
        // owned there, surviving hot-reload in native storage. The managed serializer
        // must not carry them, so neither their fields nor their resolve idioms appear.
        Assert.DoesNotContain("TargetNode", generated);
        Assert.DoesNotContain("TargetCamera", generated);
        Assert.DoesNotContain("global::Acacia.Engine.World.TryGetNode", generated);
        Assert.DoesNotContain("__node.TryGet<global::Acacia.Engine.Camera3D>", generated);
        // The bare-asset reference, by contrast, remains on the managed serializer.
        Assert.Contains("NodeAsset", generated);
    }

    [Fact]
    public void Serializer_BareAssetField_WritesAssetIdAndResolvesViaAssets()
    {
        string? generated = RunAndGetSource(DiagnosticStubs + RefScript, "ScriptSerializer.g.cs");
        Assert.NotNull(generated);
        // Write: emit the asset's AssetId Guid string.
        Assert.Contains("as global::Acacia.Engine.Asset", generated);
        // Read: eager-resolve via Assets.TryGetLoaded with the concrete asset type.
        Assert.Contains("global::Acacia.Engine.Assets.TryGetLoaded(__assetRef, out global::Acacia.Engine.NodeAsset? __asset)", generated);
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
        Assert.Contains("TargetNode", generated);
        Assert.Contains("TargetCamera", generated);
        // Both ref fields carry rustType [u8; 16] and typeTag 18. The manifest JSON
        // is embedded as a C# verbatim string, so quotes appear doubled.
        Assert.Contains("[u8; 16]", generated);
        Assert.Contains("\"\"typeTag\"\":18", generated);
        // The bare-asset reference stays on the opaque path (no native field entry).
        Assert.DoesNotContain("NodeAsset", generated);
    }

    // ---- Byte-level round-trip through a runnable, compiled serializer (no native) ----

    [Fact]
    public void RoundTrip_BareAssetPersists_NodeAndComponentAreBlobAuthoritative()
    {
        Assembly asm = CompileRunnableSerializer(RefScript);

        // Resolve the engine-surface types from the freshly compiled assembly.
        Type tNodeId = asm.GetType("Acacia.Engine.NodeId")!;
        Type tNode = asm.GetType("Acacia.Engine.Node")!;
        Type tAssetId = asm.GetType("Acacia.Engine.AssetId")!;
        Type tCamera = asm.GetType("Acacia.Engine.Camera3D")!;
        Type tAsset = asm.GetType("Acacia.Engine.NodeAsset")!;
        Type tNodeReg = asm.GetType("Acacia.Engine.NodeRegistry")!;
        Type tAssetReg = asm.GetType("Acacia.Engine.AssetRegistry")!;
        Type tScript = asm.GetType("RefHolder")!;
        Type tSerializer = asm.GetType("Acacia.Engine.GeneratedScriptSerializer")!;

        var nodeGuid = Guid.NewGuid();
        var camOwnerGuid = Guid.NewGuid();
        var assetGuid = Guid.NewGuid();

        // Build a live Node and register it.
        object node = Activator.CreateInstance(tNode)!;
        tNode.GetField("Id")!.SetValue(node, Activator.CreateInstance(tNodeId, nodeGuid));
        tNodeReg.GetMethod("AddNode")!.Invoke(null, new[] { node });

        // Build a live Camera3D on its own node and register both.
        object camera = Activator.CreateInstance(tCamera)!;
        tCamera.GetField("OwnerId")!.SetValue(camera, camOwnerGuid);
        object camNode = Activator.CreateInstance(tNode)!;
        tNode.GetField("Id")!.SetValue(camNode, Activator.CreateInstance(tNodeId, camOwnerGuid));
        tNodeReg.GetMethod("AddNode")!.Invoke(null, new[] { camNode });
        tNodeReg.GetMethod("AddComponent")!.Invoke(null, new object[] { camOwnerGuid, camera });

        // Build a loaded NodeAsset and register it.
        object asset = Activator.CreateInstance(tAsset)!;
        tAsset.GetProperty("Id")!.SetValue(asset, Activator.CreateInstance(tAssetId, assetGuid));
        tAssetReg.GetMethod("Add")!.Invoke(null, new[] { asset });

        // Populate a script instance with the three references.
        object script = Activator.CreateInstance(tScript)!;
        tScript.GetField("TargetNode")!.SetValue(script, node);
        tScript.GetField("TargetCamera")!.SetValue(script, camera);
        tScript.GetField("NodeAsset")!.SetValue(script, asset);

        // Serialize.
        byte[] bytes;
        using (var ms = new MemoryStream())
        using (var writer = new BinaryWriter(ms))
        {
            Invoke(tSerializer.GetMethod("Serialize", BindingFlags.NonPublic | BindingFlags.Static)!, script, writer);
            writer.Flush();
            bytes = ms.ToArray();
        }

        // Node and component references are blob-authoritative: the managed serializer
        // does not carry them, so their guids never appear in the serialized bytes.
        // Only the bare asset's guid is present.
        string text = System.Text.Encoding.UTF8.GetString(bytes);
        Assert.DoesNotContain(nodeGuid.ToString(), text);
        Assert.DoesNotContain(camOwnerGuid.ToString(), text);
        Assert.Contains(assetGuid.ToString(), text);

        // Deserialize into a fresh instance.
        object fresh = Activator.CreateInstance(tScript)!;
        using (var ms = new MemoryStream(bytes))
        using (var reader = new BinaryReader(ms))
        {
            reader.ReadString(); // type name
            int fieldCount = reader.ReadInt32();
            Invoke(tSerializer.GetMethod("DeserializeFields", BindingFlags.NonPublic | BindingFlags.Static)!, fresh, reader, fieldCount);
        }

        // The node/component fields are not restored by the serializer (they live in
        // the ECS blob, which this serializer-only harness does not model): default null.
        Assert.Null(tScript.GetField("TargetNode")!.GetValue(fresh));
        Assert.Null(tScript.GetField("TargetCamera")!.GetValue(fresh));

        // The bare asset reference still round-trips through the managed serializer and
        // resolves back to the registered instance's AssetId.
        object? freshAsset = tScript.GetField("NodeAsset")!.GetValue(fresh);
        Assert.NotNull(freshAsset);
        object freshAssetId = tAsset.GetProperty("Id")!.GetValue(freshAsset)!;
        Assert.Equal(assetGuid, (Guid)tAssetId.GetProperty("Value")!.GetValue(freshAssetId)!);
    }

    [Fact]
    public void RoundTrip_UnsetReferences_ResolveToNull()
    {
        Assembly asm = CompileRunnableSerializer(RefScript);
        Type tScript = asm.GetType("RefHolder")!;
        Type tSerializer = asm.GetType("Acacia.Engine.GeneratedScriptSerializer")!;

        // An instance with no references assigned (all null/default).
        object script = Activator.CreateInstance(tScript)!;

        byte[] bytes;
        using (var ms = new MemoryStream())
        using (var writer = new BinaryWriter(ms))
        {
            Invoke(tSerializer.GetMethod("Serialize", BindingFlags.NonPublic | BindingFlags.Static)!, script, writer);
            writer.Flush();
            bytes = ms.ToArray();
        }

        object fresh = Activator.CreateInstance(tScript)!;
        using (var ms = new MemoryStream(bytes))
        using (var reader = new BinaryReader(ms))
        {
            reader.ReadString();
            int fieldCount = reader.ReadInt32();
            Invoke(tSerializer.GetMethod("DeserializeFields", BindingFlags.NonPublic | BindingFlags.Static)!, fresh, reader, fieldCount);
        }

        Assert.Null(tScript.GetField("TargetNode")!.GetValue(fresh));
        Assert.Null(tScript.GetField("TargetCamera")!.GetValue(fresh));
        Assert.Null(tScript.GetField("NodeAsset")!.GetValue(fresh));
    }

    [Fact]
    public void RoundTrip_DanglingReferences_ResolveToNull()
    {
        Assembly asm = CompileRunnableSerializer(RefScript);
        Type tNodeId = asm.GetType("Acacia.Engine.NodeId")!;
        Type tNode = asm.GetType("Acacia.Engine.Node")!;
        Type tAssetId = asm.GetType("Acacia.Engine.AssetId")!;
        Type tCamera = asm.GetType("Acacia.Engine.Camera3D")!;
        Type tAsset = asm.GetType("Acacia.Engine.NodeAsset")!;
        Type tScript = asm.GetType("RefHolder")!;
        Type tSerializer = asm.GetType("Acacia.Engine.GeneratedScriptSerializer")!;

        // Build references that are NOT registered in any registry (dangling targets).
        object node = Activator.CreateInstance(tNode)!;
        tNode.GetField("Id")!.SetValue(node, Activator.CreateInstance(tNodeId, Guid.NewGuid()));
        object camera = Activator.CreateInstance(tCamera)!;
        tCamera.GetField("OwnerId")!.SetValue(camera, Guid.NewGuid());
        object asset = Activator.CreateInstance(tAsset)!;
        tAsset.GetProperty("Id")!.SetValue(asset, Activator.CreateInstance(tAssetId, Guid.NewGuid()));

        object script = Activator.CreateInstance(tScript)!;
        tScript.GetField("TargetNode")!.SetValue(script, node);
        tScript.GetField("TargetCamera")!.SetValue(script, camera);
        tScript.GetField("NodeAsset")!.SetValue(script, asset);

        byte[] bytes;
        using (var ms = new MemoryStream())
        using (var writer = new BinaryWriter(ms))
        {
            Invoke(tSerializer.GetMethod("Serialize", BindingFlags.NonPublic | BindingFlags.Static)!, script, writer);
            writer.Flush();
            bytes = ms.ToArray();
        }

        object fresh = Activator.CreateInstance(tScript)!;
        using (var ms = new MemoryStream(bytes))
        using (var reader = new BinaryReader(ms))
        {
            reader.ReadString();
            int fieldCount = reader.ReadInt32();
            Invoke(tSerializer.GetMethod("DeserializeFields", BindingFlags.NonPublic | BindingFlags.Static)!, fresh, reader, fieldCount);
        }

        // No throw on dangling targets; each resolves to null.
        Assert.Null(tScript.GetField("TargetNode")!.GetValue(fresh));
        Assert.Null(tScript.GetField("TargetCamera")!.GetValue(fresh));
        Assert.Null(tScript.GetField("NodeAsset")!.GetValue(fresh));
    }

    /// <summary>
    /// Runs the generator over the runtime-stub surface + the given script, takes the
    /// generated ScriptSerializer source, and compiles it together with the user source
    /// into a runnable assembly. Only the serializer file is included (the other generated
    /// files target the native host surface, which the runtime stubs do not provide).
    /// Asserts there are no generator or compilation errors.
    /// </summary>
    private static Assembly CompileRunnableSerializer(string script)
    {
        string userSource = RuntimeStubs + script;
        var userTree = CSharpSyntaxTree.ParseText(userSource);
        MetadataReference[] refs = PlatformReferences();

        var compilation = CSharpCompilation.Create(
            "Acacia.Engine",
            new[] { userTree },
            refs,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        var generator = new BehaviourRegistrationGenerator();
        GeneratorDriver driver = CSharpGeneratorDriver.Create(generator);
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out var genDiagnostics);

        Assert.DoesNotContain(genDiagnostics, d => d.Severity == DiagnosticSeverity.Error);

        string? serializerSource = null;
        foreach (var generated in driver.GetRunResult().Results[0].GeneratedSources)
        {
            if (generated.HintName == "ScriptSerializer.g.cs")
                serializerSource = generated.SourceText.ToString();
        }
        Assert.NotNull(serializerSource);

        var runnable = CSharpCompilation.Create(
            "RefSerRunnable_" + Guid.NewGuid().ToString("N"),
            new[] { userTree, CSharpSyntaxTree.ParseText(serializerSource!) },
            refs,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        using var peStream = new MemoryStream();
        EmitResult emit = runnable.Emit(peStream);
        if (!emit.Success)
        {
            string errors = string.Join(
                Environment.NewLine,
                emit.Diagnostics.Where(d => d.Severity == DiagnosticSeverity.Error).Select(d => d.ToString()));
            Assert.True(emit.Success, "Generated serializer failed to compile:" + Environment.NewLine + errors);
        }

        peStream.Seek(0, SeekOrigin.Begin);
        return Assembly.Load(peStream.ToArray());
    }

    /// <summary>Invoke a reflected method, unwrapping the target exception for clear failures.</summary>
    private static object? Invoke(MethodInfo method, params object?[] args)
    {
        try
        {
            return method.Invoke(null, args);
        }
        catch (TargetInvocationException tie) when (tie.InnerException != null)
        {
            throw new Xunit.Sdk.XunitException(
                $"{method.Name} threw {tie.InnerException.GetType().Name}: {tie.InnerException}");
        }
    }
}
