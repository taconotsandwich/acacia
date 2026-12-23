using Mono.Cecil;
using Mono.Cecil.Cil;
using Xunit;
using static Acacia.Weaver.ShippedMetadata.ShippedMetadataCanonicalizer;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{
    // ------------------------------------------------------------------
    // Tier-2 reference weave: asset / node / component GUID-slot properties
    // ------------------------------------------------------------------

    private const string RefMoverFqn = "Acacia.Weaver.TestFixtures.SynthesizedRefMover";

    [Fact]
    public void Tier2_weave_rewrites_reference_fields_to_blob_properties()
    {
        var dll = BuildTier2FixtureAssembly(withLdflda: false);
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(RefMoverFqn);

        // Each reference field was removed and replaced by a same-named property.
        foreach (var fieldName in new[] { "AssetField", "NodeField", "CameraField" })
        {
            Assert.DoesNotContain(type.Fields, f => f.Name == fieldName);
            var property = Assert.Single(type.Properties, p => p.Name == fieldName);
            Assert.NotNull(property.GetMethod);
            Assert.NotNull(property.SetMethod);
        }

        // Each accessor routes through the matching typed reference helper — asset
        // through AssetRef, node through World.TryGetNode, component through TryGet —
        // and never through the value-field Unsafe.Read/WriteUnaligned path.
        var asset = type.Properties.Single(p => p.Name == "AssetField");
        Assert.Equal(1, CountCalls(asset.GetMethod.Body.Instructions, "ReadAssetRefField"));
        Assert.Equal(1, CountCalls(asset.SetMethod.Body.Instructions, "WriteAssetRefField"));

        var node = type.Properties.Single(p => p.Name == "NodeField");
        Assert.Equal(1, CountCalls(node.GetMethod.Body.Instructions, "ReadNodeRefField"));
        Assert.Equal(1, CountCalls(node.SetMethod.Body.Instructions, "WriteNodeRefField"));

        var camera = type.Properties.Single(p => p.Name == "CameraField");
        Assert.Equal(1, CountCalls(camera.GetMethod.Body.Instructions, "ReadComponentRefField"));
        Assert.Equal(1, CountCalls(camera.SetMethod.Body.Instructions, "WriteComponentRefField"));

        Assert.Equal(0, CountCalls(node.GetMethod.Body.Instructions, "ReadUnaligned"));
        Assert.Equal(0, CountCalls(node.GetMethod.Body.Instructions, "GetScriptFieldBlobSpan"));

        // The constructor's reference field-initializer store was discarded like any
        // woven field: the blob is authoritative and not attached during construction.
        var ctor = type.Methods.Single(m => m.IsConstructor && !m.IsStatic);
        Assert.DoesNotContain(ctor.Body.Instructions, i => i.OpCode == OpCodes.Stfld);

        // Every remaining field access site was rewritten to the accessors.
        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(tick.Body.Instructions, i => i.OpCode == OpCodes.Ldfld || i.OpCode == OpCodes.Stfld);

        // The per-type woven table records name:offset:size:tag for all three, in
        // offset order, with the 16-byte GUID-slot size and the ref tags (17/18).
        var attribute = Assert.Single(type.CustomAttributes, a =>
            a.AttributeType.FullName == "Acacia.Engine.CompilerServices.AcaciaWovenFieldsAttribute"
        );
        Assert.Equal(
            "1:AssetField:0:16:17;2:NodeField:16:16:18;3:CameraField:32:16:18",
            (string)attribute.ConstructorArguments[2].Value
        );
    }

    [Fact]
    public void Tier2_woven_reference_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        var unwoven = BuildTier2FixtureAssembly(withLdflda: false);
        var woven = BuildTier2FixtureAssembly(withLdflda: false);
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));

        // The synthesized reference accessors (typed helper calls, upcast component
        // arguments, generic asset instantiation) must be fully verifiable IL.
        Assert.Empty(RunIlVerify(ilverify, unwoven));
        Assert.Empty(RunIlVerify(ilverify, woven));
    }

    [Theory]
    [InlineData(Tier2ForeignIdentity.AssetRef, "AssetField", "not an AssetRef<T>")]
    [InlineData(Tier2ForeignIdentity.Node, "NodeField", "neither a Node nor a Component")]
    [InlineData(Tier2ForeignIdentity.Component, "CameraField", "neither a Node nor a Component")]
    public void Tier2_manifest_rejects_foreign_same_name_engine_reference_types(
        Tier2ForeignIdentity foreignIdentity,
        string fieldName,
        string expected
    )
    {
        string dll = BuildTier2FixtureAssembly(withLdflda: false, foreignIdentity: foreignIdentity);

        WeaverException error = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(RefMoverFqn, error.Message);
        Assert.Contains(fieldName, error.Message);
        Assert.Contains(expected, error.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier2_weave_errors_loudly_on_ldflda_of_reference_field()
    {
        var dll = BuildTier2FixtureAssembly(withLdflda: true);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("ldflda", ex.Message);
        Assert.Contains(RefMoverFqn + ".NodeField", ex.Message);

        Assert.Null(Weaver.Inspect(dll));
    }

    /// Synthesize a post-generator game assembly whose one script carries the three
    /// reference-field categories — an <c>AssetRef&lt;NodeAsset&gt;</c> (tag 17), a
    /// <c>Node</c> (tag 18), and a <c>Camera3D</c> component (tag 18) — a constructor
    /// initializer, and a read+write site per field, plus the baked manifest naming
    /// them. With <paramref name="withLdflda"/> a method takes the node ref by address.
    private static string BuildTier2FixtureAssembly(
        bool withLdflda,
        Tier2ForeignIdentity foreignIdentity = Tier2ForeignIdentity.None
    )
    {
        var dir = ScratchDirectory.Create("acacia-weaver-tier2-");
        var dll = Path.Combine(dir, "WeaveGame.dll");

        var resolver = new DefaultAssemblyResolver();
        resolver.AddSearchDirectory(AppContext.BaseDirectory);

        var name = new AssemblyNameDefinition("WeaveGame", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(
            name,
            "WeaveGame",
            new ModuleParameters { Kind = ModuleKind.Dll, AssemblyResolver = resolver }
        );
        var module = assembly.MainModule;

        using var engine = AssemblyDefinition.ReadAssembly(Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"));
        var engineModule = engine.MainModule;

        var scriptBaseDefinition = engineModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBase = module.ImportReference(scriptBaseDefinition);
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0)
        );

        var mover = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedRefMover",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase
        );
        module.Types.Add(mover);

        TypeReference nodeType = module.ImportReference(engineModule.GetType("Acacia.Engine.Node"));
        TypeReference cameraType = module.ImportReference(engineModule.GetType("Acacia.Engine.Rendering3D.Camera3D"));
        TypeReference assetRefOpen = module.ImportReference(engineModule.GetType("Acacia.Engine.AssetRef`1"));
        if (foreignIdentity == Tier2ForeignIdentity.AssetRef)
        {
            var foreignAssetRef = new TypeDefinition(
                "Acacia.Engine",
                "AssetRef`1",
                TypeAttributes.Public
                    | TypeAttributes.Sealed
                    | TypeAttributes.SequentialLayout
                    | TypeAttributes.BeforeFieldInit,
                module.ImportReference(typeof(ValueType))
            );
            foreignAssetRef.GenericParameters.Add(new GenericParameter("T", foreignAssetRef));
            module.Types.Add(foreignAssetRef);
            assetRefOpen = foreignAssetRef;
        }
        if (foreignIdentity == Tier2ForeignIdentity.Node)
        {
            var foreignNode = new TypeDefinition(
                "Acacia.Engine",
                "Node",
                TypeAttributes.Public | TypeAttributes.Class,
                module.TypeSystem.Object
            );
            module.Types.Add(foreignNode);
            nodeType = foreignNode;
        }
        if (foreignIdentity == Tier2ForeignIdentity.Component)
        {
            var foreignComponent = new TypeDefinition(
                "Acacia.Engine",
                "Component",
                TypeAttributes.Public | TypeAttributes.Class,
                module.TypeSystem.Object
            );
            var foreignCamera = new TypeDefinition(
                "Acacia.Engine.Cameras3D",
                "Camera3D",
                TypeAttributes.Public | TypeAttributes.Class,
                foreignComponent
            );
            module.Types.Add(foreignComponent);
            module.Types.Add(foreignCamera);
            cameraType = foreignCamera;
        }
        var assetRefInstance = new GenericInstanceType(assetRefOpen);
        assetRefInstance.GenericArguments.Add(module.ImportReference(engineModule.GetType("Acacia.Engine.NodeAsset")));

        var assetField = new FieldDefinition("AssetField", FieldAttributes.Public, assetRefInstance);
        var nodeField = new FieldDefinition("NodeField", FieldAttributes.Public, nodeType);
        var cameraField = new FieldDefinition("CameraField", FieldAttributes.Public, cameraType);
        mover.Fields.Add(assetField);
        mover.Fields.Add(nodeField);
        mover.Fields.Add(cameraField);

        // Constructor with a reference field initializer (`NodeField = null;`) in the
        // store-before-base-call order the C# compiler emits.
        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public
                | MethodAttributes.HideBySig
                | MethodAttributes.SpecialName
                | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void
        );
        var ctorIl = ctor.Body.GetILProcessor();
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Ldnull);
        ctorIl.Emit(OpCodes.Stfld, nodeField);
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        ctorIl.Emit(OpCodes.Ret);
        mover.Methods.Add(ctor);

        // A read+write site per field: `X = X;` for the two reference types, and an
        // AssetRef local round-trip that reads then writes the asset field.
        var tick = new MethodDefinition("Tick", MethodAttributes.Public, module.TypeSystem.Void);
        var tickIl = tick.Body.GetILProcessor();
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, assetField);
        tickIl.Emit(OpCodes.Stfld, assetField);
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, nodeField);
        tickIl.Emit(OpCodes.Stfld, nodeField);
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, cameraField);
        tickIl.Emit(OpCodes.Stfld, cameraField);
        tickIl.Emit(OpCodes.Ret);
        mover.Methods.Add(tick);

        if (withLdflda)
        {
            var grab = new MethodDefinition("Grab", MethodAttributes.Public, module.TypeSystem.Void);
            var grabIl = grab.Body.GetILProcessor();
            grabIl.Emit(OpCodes.Ldarg_0);
            grabIl.Emit(OpCodes.Ldflda, nodeField);
            grabIl.Emit(OpCodes.Pop);
            grabIl.Emit(OpCodes.Ret);
            mover.Methods.Add(grab);
        }

        // The baked manifest exactly as the source generator emits it: each reference
        // is a 16-byte GUID slot (align 1) with the asset (17) or world (18) tag.
        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object
        );
        module.Types.Add(manifest);
        var json = new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal | FieldAttributes.HasDefault,
            module.TypeSystem.String
        )
        {
            Constant =
                "{\"schemaVersion\":"
                + EcsManifestSchema
                + ",\"types\":[{\"fullName\":\""
                + RefMoverFqn
                + "\",\"typeId\":1,\"fixedFields\":["
                + "{\"name\":\"AssetField\",\"rustType\":\"test\",\"memberPath\":[\"AssetField\"],"
                + "\"size\":16,\"align\":1,\"typeTag\":17,\"hasInitializer\":true,\"defaultValue\":null},"
                + "{\"name\":\"NodeField\",\"rustType\":\"test\",\"memberPath\":[\"NodeField\"],"
                + "\"size\":16,\"align\":1,\"typeTag\":18,\"hasInitializer\":true,\"defaultValue\":null},"
                + "{\"name\":\"CameraField\",\"rustType\":\"test\",\"memberPath\":[\"CameraField\"],"
                + "\"size\":16,\"align\":1,\"typeTag\":18,\"hasInitializer\":true,\"defaultValue\":null}],"
                + "\"dynamicFields\":[],\"aggregateFields\":[]}]}\n",
        };
        manifest.Fields.Add(json);

        WriteFixtureAssembly(assembly, dll);

        File.Copy(Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"), Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }
}
