using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Runtime.Loader;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using Acacia.Weaver;
using Acacia.Weaver.Passes;
using Mono.Cecil;
using Mono.Cecil.Cil;
using Xunit;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{

    [Fact]
    public void Tier4_weave_rewrites_ref_array_fields_through_ref_helpers()
    {
        var dll = BuildTier4RefArrayFixtureAssembly();
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(RefArrayScriptFqn);

        // Each reference-element array field is gone, replaced in place by per-field
        // element forwarders (no same-named property, exactly like a value array).
        foreach (var f in new[] { "Assets", "Nodes", "Cameras" })
        {
            Assert.DoesNotContain(type.Fields, fld => fld.Name == f);
            Assert.DoesNotContain(type.Properties, p => p.Name == f);
        }

        // AssetRef elements route through the asset helpers; Node elements through the
        // node helpers; Component elements through the component helpers -- never the
        // fixed-width value helpers.
        var assetGet = Assert.Single(type.Methods, m => m.Name == "<Assets>k__ArrayGet");
        var assetSet = Assert.Single(type.Methods, m => m.Name == "<Assets>k__ArraySet");
        var assetSetAll = Assert.Single(type.Methods, m => m.Name == "<Assets>k__ArraySetAll");
        Assert.Equal(1, CountCalls(assetGet.Body.Instructions, "ReadArrayElementAssetRef"));
        Assert.Equal(1, CountCalls(assetSet.Body.Instructions, "WriteArrayElementAssetRef"));
        Assert.Equal(1, CountCalls(assetSetAll.Body.Instructions, "WriteArrayAssetRefValue"));
        Assert.Equal(0, CountCalls(assetGet.Body.Instructions, "ReadArrayElementValue"));

        var nodeGet = Assert.Single(type.Methods, m => m.Name == "<Nodes>k__ArrayGet");
        var nodeSet = Assert.Single(type.Methods, m => m.Name == "<Nodes>k__ArraySet");
        var nodeSetAll = Assert.Single(type.Methods, m => m.Name == "<Nodes>k__ArraySetAll");
        Assert.Equal(1, CountCalls(nodeGet.Body.Instructions, "ReadArrayElementNode"));
        Assert.Equal(1, CountCalls(nodeSet.Body.Instructions, "WriteArrayElementNodeRef"));
        Assert.Equal(1, CountCalls(nodeSetAll.Body.Instructions, "WriteArrayNodeRefValue"));

        var cameraGet = Assert.Single(type.Methods, m => m.Name == "<Cameras>k__ArrayGet");
        var cameraSet = Assert.Single(type.Methods, m => m.Name == "<Cameras>k__ArraySet");
        var cameraSetAll = Assert.Single(type.Methods, m => m.Name == "<Cameras>k__ArraySetAll");
        Assert.Equal(1, CountCalls(cameraGet.Body.Instructions, "ReadArrayElementComponent"));
        Assert.Equal(1, CountCalls(cameraSet.Body.Instructions, "WriteArrayElementComponentRef"));
        Assert.Equal(1, CountCalls(cameraSetAll.Body.Instructions, "WriteArrayComponentRefValue"));

        // Element accesses in Tick were fused: no managed array materialization survives.
        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(tick.Body.Instructions, i => i.OpCode == OpCodes.Ldfld);
        Assert.DoesNotContain(tick.Body.Instructions, i =>
            i.OpCode == OpCodes.Ldelem_Any || i.OpCode == OpCodes.Ldelem_Ref ||
            i.OpCode == OpCodes.Stelem_Any || i.OpCode == OpCodes.Stelem_Ref || i.OpCode == OpCodes.Ldlen);

        // The whole-array reassignments became SetAll forwarder calls, not stfld.
        var replace = type.Methods.Single(m => m.Name == "Replace");
        Assert.DoesNotContain(replace.Body.Instructions, i => i.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<Assets>k__ArraySetAll"));
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<Nodes>k__ArraySetAll"));
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<Cameras>k__ArraySetAll"));

        // The ctor's field-initializer stores were dropped: native storage is authoritative.
        var ctor = type.Methods.Single(m => m.IsConstructor && !m.IsStatic);
        Assert.DoesNotContain(ctor.Body.Instructions, i => i.OpCode == OpCodes.Stfld);

        // Each dynamic array carries a name:0:0:19 woven-table record.
        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        var record = (string)attribute.ConstructorArguments[2].Value;
        Assert.Contains(":Assets:0:0:240", record);
        Assert.Contains(":Nodes:0:0:240", record);
        Assert.Contains(":Cameras:0:0:240", record);
    }

    [Fact]
    public void Tier4_woven_ref_array_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        var unwoven = BuildTier4RefArrayFixtureAssembly();
        var woven = BuildTier4RefArrayFixtureAssembly();
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));

        // The fused reference-element accessors (generic asset/node/component helper
        // calls threading the field name) and the dropped ctor initializers must all
        // be fully verifiable IL.
        Assert.Empty(RunIlVerify(ilverify, unwoven));
        Assert.Empty(RunIlVerify(ilverify, woven));
    }

    [Fact]
    public void Tier4_ref_array_weave_is_idempotent()
    {
        var dll = BuildTier4RefArrayFixtureAssembly();
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        var second = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.DoesNotContain("tier1-field-weave", second.AppliedPasses);
    }

    [Fact]
    public void Tier4_weave_rewrites_ref_list_fields_through_ref_factories()
    {
        var dll = BuildTier4RefListFixtureAssembly();
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(RefListScriptFqn);

        foreach (var f in new[] { "Assets", "Nodes", "Cameras" })
        {
            Assert.DoesNotContain(type.Fields, fld => fld.Name == f);
            Assert.DoesNotContain(type.Properties, p => p.Name == f);
        }

        // The getter for each field binds the matching reference factory (which bakes
        // the tag and the resolve/extract marshaling); the set-all forwarder routes the
        // whole-list assignment through the matching reference writer.
        var assetGet = Assert.Single(type.Methods, m => m.Name == "<Assets>k__ListShim");
        var assetSetAll = Assert.Single(type.Methods, m => m.Name == "<Assets>k__ListSetAll");
        Assert.Equal(1, CountCalls(assetGet.Body.Instructions, "CreateAssetRefListShim"));
        Assert.Equal(0, CountCalls(assetGet.Body.Instructions, "CreateListShim"));
        Assert.Equal(1, CountCalls(assetSetAll.Body.Instructions, "WriteWholeListAssetRefs"));

        var nodeGet = Assert.Single(type.Methods, m => m.Name == "<Nodes>k__ListShim");
        var nodeSetAll = Assert.Single(type.Methods, m => m.Name == "<Nodes>k__ListSetAll");
        Assert.Equal(1, CountCalls(nodeGet.Body.Instructions, "CreateNodeRefListShim"));
        Assert.Equal(1, CountCalls(nodeSetAll.Body.Instructions, "WriteWholeListNodeRefs"));

        var cameraGet = Assert.Single(type.Methods, m => m.Name == "<Cameras>k__ListShim");
        var cameraSetAll = Assert.Single(type.Methods, m => m.Name == "<Cameras>k__ListSetAll");
        Assert.Equal(1, CountCalls(cameraGet.Body.Instructions, "CreateComponentRefListShim"));
        Assert.Equal(1, CountCalls(cameraSetAll.Body.Instructions, "WriteWholeListComponentRefs"));

        // No managed List<T> materialization survives in Tick.
        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(tick.Body.Instructions, i => i.OpCode == OpCodes.Ldfld);
        Assert.DoesNotContain(tick.Body.Instructions, CallTargetsList);

        // Each dynamic list carries a name:0:0:20 woven-table record.
        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        var record = (string)attribute.ConstructorArguments[2].Value;
        Assert.Contains(":Assets:0:0:241", record);
        Assert.Contains(":Nodes:0:0:241", record);
        Assert.Contains(":Cameras:0:0:241", record);
    }

    [Fact]
    public void Tier4_woven_ref_list_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        var unwoven = BuildTier4RefListFixtureAssembly();
        var woven = BuildTier4RefListFixtureAssembly();
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));

        Assert.Empty(RunIlVerify(ilverify, unwoven));
        Assert.Empty(RunIlVerify(ilverify, woven));
    }

    [Fact]
    public void Tier4_ref_list_weave_is_idempotent()
    {
        var dll = BuildTier4RefListFixtureAssembly();
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        var second = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.DoesNotContain("tier1-field-weave", second.AppliedPasses);
    }

    /// Rebind a member reference (imported from an open generic definition) onto a
    /// closed <see cref="GenericInstanceType"/> host, so its <c>T</c>-typed signature
    /// resolves at the element type -- the shape Roslyn emits for a
    /// <c>List&lt;EngineType&gt;</c> member call.
    private static MethodReference MakeHostInstanceGeneric(MethodReference self, GenericInstanceType instance)
    {
        var reference = new MethodReference(self.Name, self.ReturnType, instance)
        {
            HasThis = self.HasThis,
            ExplicitThis = self.ExplicitThis,
            CallingConvention = self.CallingConvention,
        };
        foreach (var parameter in self.Parameters)
        {
            reference.Parameters.Add(new ParameterDefinition(parameter.ParameterType));
        }

        foreach (var generic in self.GenericParameters)
        {
            reference.GenericParameters.Add(new GenericParameter(generic.Name, reference));
        }

        return reference;
    }

    /// Synthesize a post-generator game assembly whose one script carries the three
    /// reference-element array categories -- <c>AssetRef&lt;NodeAsset&gt;[]</c> (tag 17),
    /// <c>Node[]</c> (tag 18), and <c>Camera3D[]</c> (tag 18) -- each with a constructor
    /// initializer, an element read + element write + length read in Tick, and a
    /// whole-array reassignment in Replace, plus the baked manifest naming them under
    /// dynamicFields as dynamic arrays (kind 1).
    private static string BuildTier4RefArrayFixtureAssembly()
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-tier4-refarray-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "WeaveGame.dll");

        var resolver = new DefaultAssemblyResolver();
        resolver.AddSearchDirectory(AppContext.BaseDirectory);

        var name = new AssemblyNameDefinition("WeaveGame", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(
            name, "WeaveGame", new ModuleParameters { Kind = ModuleKind.Dll, AssemblyResolver = resolver });
        var module = assembly.MainModule;

        using var engine = AssemblyDefinition.ReadAssembly(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"));
        var engineModule = engine.MainModule;

        var scriptBaseDefinition = engineModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBase = module.ImportReference(scriptBaseDefinition);
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0));

        var script = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedRefArrayScript",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase);
        module.Types.Add(script);

        var nodeType = module.ImportReference(engineModule.GetType("Acacia.Engine.Node"));
        var cameraType = module.ImportReference(engineModule.GetType("Acacia.Engine.Cameras3D.Camera3D"));
        var assetRefInstance = new GenericInstanceType(
            module.ImportReference(engineModule.GetType("Acacia.Engine.AssetRef`1")));
        assetRefInstance.GenericArguments.Add(
            module.ImportReference(engineModule.GetType("Acacia.Engine.NodeAsset")));

        var assetsField = new FieldDefinition("Assets", FieldAttributes.Public, new ArrayType(assetRefInstance));
        var nodesField = new FieldDefinition("Nodes", FieldAttributes.Public, new ArrayType(nodeType));
        var camerasField = new FieldDefinition("Cameras", FieldAttributes.Public, new ArrayType(cameraType));
        script.Fields.Add(assetsField);
        script.Fields.Add(nodesField);
        script.Fields.Add(camerasField);

        // Constructor: `Assets = new AssetRef<NodeAsset>[3]; Nodes = new Node[3];
        // Cameras = new Camera3D[3];` in the store-before-base-call order Roslyn emits.
        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        var ctorIl = ctor.Body.GetILProcessor();
        ctorIl.Emit(OpCodes.Ldarg_0); ctorIl.Emit(OpCodes.Ldc_I4_3); ctorIl.Emit(OpCodes.Newarr, assetRefInstance); ctorIl.Emit(OpCodes.Stfld, assetsField);
        ctorIl.Emit(OpCodes.Ldarg_0); ctorIl.Emit(OpCodes.Ldc_I4_3); ctorIl.Emit(OpCodes.Newarr, nodeType); ctorIl.Emit(OpCodes.Stfld, nodesField);
        ctorIl.Emit(OpCodes.Ldarg_0); ctorIl.Emit(OpCodes.Ldc_I4_3); ctorIl.Emit(OpCodes.Newarr, cameraType); ctorIl.Emit(OpCodes.Stfld, camerasField);
        ctorIl.Emit(OpCodes.Ldarg_0); ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        ctorIl.Emit(OpCodes.Ret);
        script.Methods.Add(ctor);

        // Tick: one element read + one element write + one length read per field. The
        // AssetRef element is a struct (ldelem.any/stelem.any of a default local); the
        // Node/Component elements are references (ldelem.ref/stelem.ref of null).
        var tick = new MethodDefinition("Tick", MethodAttributes.Public, module.TypeSystem.Void);
        tick.Body.InitLocals = true;
        var assetLocal = new VariableDefinition(assetRefInstance);
        tick.Body.Variables.Add(assetLocal);
        var tickIl = tick.Body.GetILProcessor();

        // AssetRef element: read `_ = Assets[0];`, write `Assets[1] = default;`, `_ = Assets.Length;`.
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, assetsField); tickIl.Emit(OpCodes.Ldc_I4_0); tickIl.Emit(OpCodes.Ldelem_Any, assetRefInstance); tickIl.Emit(OpCodes.Pop);
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, assetsField); tickIl.Emit(OpCodes.Ldc_I4_1);
        tickIl.Emit(OpCodes.Ldloca_S, assetLocal); tickIl.Emit(OpCodes.Initobj, assetRefInstance); tickIl.Emit(OpCodes.Ldloc, assetLocal);
        tickIl.Emit(OpCodes.Stelem_Any, assetRefInstance);
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, assetsField); tickIl.Emit(OpCodes.Ldlen); tickIl.Emit(OpCodes.Conv_I4); tickIl.Emit(OpCodes.Pop);

        // Node element: read/write/length.
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, nodesField); tickIl.Emit(OpCodes.Ldc_I4_0); tickIl.Emit(OpCodes.Ldelem_Ref); tickIl.Emit(OpCodes.Pop);
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, nodesField); tickIl.Emit(OpCodes.Ldc_I4_1); tickIl.Emit(OpCodes.Ldnull); tickIl.Emit(OpCodes.Stelem_Ref);
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, nodesField); tickIl.Emit(OpCodes.Ldlen); tickIl.Emit(OpCodes.Conv_I4); tickIl.Emit(OpCodes.Pop);

        // Component element: read/write/length.
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, camerasField); tickIl.Emit(OpCodes.Ldc_I4_0); tickIl.Emit(OpCodes.Ldelem_Ref); tickIl.Emit(OpCodes.Pop);
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, camerasField); tickIl.Emit(OpCodes.Ldc_I4_1); tickIl.Emit(OpCodes.Ldnull); tickIl.Emit(OpCodes.Stelem_Ref);
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, camerasField); tickIl.Emit(OpCodes.Ldlen); tickIl.Emit(OpCodes.Conv_I4); tickIl.Emit(OpCodes.Pop);
        tickIl.Emit(OpCodes.Ret);
        script.Methods.Add(tick);

        // Replace: whole-array reassignment per field.
        var replace = new MethodDefinition("Replace", MethodAttributes.Public, module.TypeSystem.Void);
        var replaceIl = replace.Body.GetILProcessor();
        replaceIl.Emit(OpCodes.Ldarg_0); replaceIl.Emit(OpCodes.Ldc_I4_2); replaceIl.Emit(OpCodes.Newarr, assetRefInstance); replaceIl.Emit(OpCodes.Stfld, assetsField);
        replaceIl.Emit(OpCodes.Ldarg_0); replaceIl.Emit(OpCodes.Ldc_I4_2); replaceIl.Emit(OpCodes.Newarr, nodeType); replaceIl.Emit(OpCodes.Stfld, nodesField);
        replaceIl.Emit(OpCodes.Ldarg_0); replaceIl.Emit(OpCodes.Ldc_I4_2); replaceIl.Emit(OpCodes.Newarr, cameraType); replaceIl.Emit(OpCodes.Stfld, camerasField);
        replaceIl.Emit(OpCodes.Ret);
        script.Methods.Add(replace);

        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        module.Types.Add(manifest);
        var json = new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal | FieldAttributes.HasDefault,
            module.TypeSystem.String)
        {
            Constant =
                "{\"schemaVersion\":1,\"types\":[{\"fullName\":\"" + RefArrayScriptFqn + "\",\"typeId\":1,\"fixedFields\":[]," +
                "\"dynamicFields\":[" +
                "{\"name\":\"Assets\",\"memberPath\":[\"Assets\"],\"kind\":1,\"elementTag\":17,\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}," +
                "{\"name\":\"Nodes\",\"memberPath\":[\"Nodes\"],\"kind\":1,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}," +
                "{\"name\":\"Cameras\",\"memberPath\":[\"Cameras\"],\"kind\":1,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}],\"aggregateFields\":[]}]}",
        };
        manifest.Fields.Add(json);

        WriteSchemaV1FixtureAssembly(assembly, dll);

        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    /// Synthesize a post-generator game assembly whose one script carries the three
    /// reference-element list categories -- <c>List&lt;AssetRef&lt;NodeAsset&gt;&gt;</c>
    /// (tag 17), <c>List&lt;Node&gt;</c> (tag 18), and <c>List&lt;Camera3D&gt;</c>
    /// (tag 18) -- each with a constructor initializer, an Add + indexer-read in Tick,
    /// and a whole-list reassignment in Replace, plus the baked manifest naming them
    /// under dynamicFields as dynamic lists (kind 2).
    private static string BuildTier4RefListFixtureAssembly()
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-tier4-reflist-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "WeaveGame.dll");

        var resolver = new DefaultAssemblyResolver();
        resolver.AddSearchDirectory(AppContext.BaseDirectory);

        var name = new AssemblyNameDefinition("WeaveGame", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(
            name, "WeaveGame", new ModuleParameters { Kind = ModuleKind.Dll, AssemblyResolver = resolver });
        var module = assembly.MainModule;

        using var engine = AssemblyDefinition.ReadAssembly(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"));
        var engineModule = engine.MainModule;

        var scriptBaseDefinition = engineModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBase = module.ImportReference(scriptBaseDefinition);
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0));

        var script = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedRefListScript",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase);
        module.Types.Add(script);

        var nodeType = module.ImportReference(engineModule.GetType("Acacia.Engine.Node"));
        var cameraType = module.ImportReference(engineModule.GetType("Acacia.Engine.Cameras3D.Camera3D"));
        var assetRefInstance = new GenericInstanceType(
            module.ImportReference(engineModule.GetType("Acacia.Engine.AssetRef`1")));
        assetRefInstance.GenericArguments.Add(
            module.ImportReference(engineModule.GetType("Acacia.Engine.NodeAsset")));

        // The open BCL List<T> definition, imported once; its members are rebound onto
        // each closed element instance so their T-typed signatures resolve.
        var listOpenDef = module.ImportReference(typeof(List<>)).Resolve();
        var listCtorOpen = module.ImportReference(listOpenDef.Methods.Single(
            m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0));
        var listAddOpen = module.ImportReference(listOpenDef.Methods.Single(
            m => m.Name == "Add" && m.Parameters.Count == 1));
        var listGetItemOpen = module.ImportReference(listOpenDef.Methods.Single(
            m => m.Name == "get_Item" && m.Parameters.Count == 1));

        (FieldDefinition Field, GenericInstanceType ListType, TypeReference Element, bool IsStruct) MakeField(
            string fieldName, TypeReference element, bool isStruct)
        {
            var listType = new GenericInstanceType(module.ImportReference(listOpenDef));
            listType.GenericArguments.Add(element);
            var field = new FieldDefinition(fieldName, FieldAttributes.Public, listType);
            script.Fields.Add(field);
            return (field, listType, element, isStruct);
        }

        var assets = MakeField("Assets", assetRefInstance, isStruct: true);
        var nodes = MakeField("Nodes", nodeType, isStruct: false);
        var cameras = MakeField("Cameras", cameraType, isStruct: false);
        var all = new[] { assets, nodes, cameras };

        // Constructor: `Field = new List<T>();` per field, store-before-base-call.
        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        var ctorIl = ctor.Body.GetILProcessor();
        foreach (var f in all)
        {
            ctorIl.Emit(OpCodes.Ldarg_0);
            ctorIl.Emit(OpCodes.Newobj, MakeHostInstanceGeneric(listCtorOpen, f.ListType));
            ctorIl.Emit(OpCodes.Stfld, f.Field);
        }

        ctorIl.Emit(OpCodes.Ldarg_0); ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        ctorIl.Emit(OpCodes.Ret);
        script.Methods.Add(ctor);

        // Tick: `Field.Add(<elem>); _ = Field[0];` per field. A struct element pushes a
        // default local; a reference element pushes null.
        var tick = new MethodDefinition("Tick", MethodAttributes.Public, module.TypeSystem.Void);
        tick.Body.InitLocals = true;
        var assetLocal = new VariableDefinition(assetRefInstance);
        tick.Body.Variables.Add(assetLocal);
        var tickIl = tick.Body.GetILProcessor();
        foreach (var f in all)
        {
            tickIl.Emit(OpCodes.Ldarg_0);
            tickIl.Emit(OpCodes.Ldfld, f.Field);
            if (f.IsStruct)
            {
                tickIl.Emit(OpCodes.Ldloca_S, assetLocal);
                tickIl.Emit(OpCodes.Initobj, assetRefInstance);
                tickIl.Emit(OpCodes.Ldloc, assetLocal);
            }
            else
            {
                tickIl.Emit(OpCodes.Ldnull);
            }

            tickIl.Emit(OpCodes.Callvirt, MakeHostInstanceGeneric(listAddOpen, f.ListType));

            tickIl.Emit(OpCodes.Ldarg_0);
            tickIl.Emit(OpCodes.Ldfld, f.Field);
            tickIl.Emit(OpCodes.Ldc_I4_0);
            tickIl.Emit(OpCodes.Callvirt, MakeHostInstanceGeneric(listGetItemOpen, f.ListType));
            tickIl.Emit(OpCodes.Pop);
        }

        tickIl.Emit(OpCodes.Ret);
        script.Methods.Add(tick);

        // Replace: whole-list reassignment per field (`Field = new List<T>();`).
        var replace = new MethodDefinition("Replace", MethodAttributes.Public, module.TypeSystem.Void);
        var replaceIl = replace.Body.GetILProcessor();
        foreach (var f in all)
        {
            replaceIl.Emit(OpCodes.Ldarg_0);
            replaceIl.Emit(OpCodes.Newobj, MakeHostInstanceGeneric(listCtorOpen, f.ListType));
            replaceIl.Emit(OpCodes.Stfld, f.Field);
        }

        replaceIl.Emit(OpCodes.Ret);
        script.Methods.Add(replace);

        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        module.Types.Add(manifest);
        var json = new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal | FieldAttributes.HasDefault,
            module.TypeSystem.String)
        {
            Constant =
                "{\"schemaVersion\":1,\"types\":[{\"fullName\":\"" + RefListScriptFqn + "\",\"typeId\":1,\"fixedFields\":[]," +
                "\"dynamicFields\":[" +
                "{\"name\":\"Assets\",\"memberPath\":[\"Assets\"],\"kind\":2,\"elementTag\":17,\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}," +
                "{\"name\":\"Nodes\",\"memberPath\":[\"Nodes\"],\"kind\":2,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}," +
                "{\"name\":\"Cameras\",\"memberPath\":[\"Cameras\"],\"kind\":2,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}],\"aggregateFields\":[]}]}",
        };
        manifest.Fields.Add(json);

        WriteSchemaV1FixtureAssembly(assembly, dll);

        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    // ------------------------------------------------------------------
    // Tier 4.5 — Dictionary<TKey,TValue> and HashSet<T> live views
    // ------------------------------------------------------------------

    private const string CollectionScriptFqn =
        "Acacia.Weaver.TestFixtures.SynthesizedCollectionScript";
    private const string DictionaryOpenTypeFullName = "System.Collections.Generic.Dictionary`2";
    private const string DictionaryEnumeratorFullName =
        "System.Collections.Generic.Dictionary`2/Enumerator";
    private const string DictionaryKeyCollectionFullName =
        "System.Collections.Generic.Dictionary`2/KeyCollection";
    private const string DictionaryValueCollectionFullName =
        "System.Collections.Generic.Dictionary`2/ValueCollection";
    private const string DictionaryKeyEnumeratorFullName =
        "System.Collections.Generic.Dictionary`2/KeyCollection/Enumerator";
    private const string DictionaryValueEnumeratorFullName =
        "System.Collections.Generic.Dictionary`2/ValueCollection/Enumerator";
    private const string HashSetOpenTypeFullName = "System.Collections.Generic.HashSet`1";
    private const string HashSetEnumeratorFullName = "System.Collections.Generic.HashSet`1/Enumerator";
    private const string MathCollectionScriptFqn =
        "Acacia.Weaver.TestFixtures.SynthesizedMathCollectionScript";
    private const string AggregateCollectionScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateCollectionScript";
    private const string AggregateRootScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateRootScript";
    private const string AggregateAliasMutationScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateAliasMutationScript";
    private const string AggregateIntermediateCollectionScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateIntermediateCollectionScript";
    private const string AggregateStructRootScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateStructRootScript";
    private const string PrivateCtorAggregateRootScriptFqn =
        "Acacia.Weaver.TestFixtures.PrivateCtorAggregateRootScript";
    private const string AggregateInheritedRootScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateInheritedRootScript";
    private const string AggregateBranchMutationScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateBranchMutationScript";
    private const string AggregateRefEscapeScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateRefEscapeScript";
    private const string AggregateByValueEscapeScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateByValueEscapeScript";
    private const string AggregateAliasReturnScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateAliasReturnScript";
    private const string AggregateNestedGenericScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateNestedGenericScript";
    private const string AggregateCtorScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateCtorScript";
    private const string AggregateSharedRootBaseScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateSharedRootBaseScript";
    private const string AggregateSharedRootScriptAFqn =
        "Acacia.Weaver.TestFixtures.AggregateSharedRootScriptA";
    private const string AggregateSharedRootScriptBFqn =
        "Acacia.Weaver.TestFixtures.AggregateSharedRootScriptB";
    private const string AggregateHiddenScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateHiddenScript";
    private const string AggregateNonSerializedHiddenScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateNonSerializedHiddenScript";

    public enum CollectionFixtureFlaw
    {
        None,
        DictionaryLdflda,
        SetLdflda,
        ConcreteDictionarySink,
        ConcreteProjectionSink,
        CollectionsMarshal,
        CustomComparer,
        UnsupportedMember,
        ObjectSink,
        ReferenceEqualsNull,
        GetType,
        SetObjectSink,
        MixedProjectionProducer,
        MixedDictionaryEnumeratorProducer,
        MixedSetEnumeratorProducer,
        MixedCompoundDictionaryLocal,
        CompoundDictionaryLocalAddress,
    }
}
