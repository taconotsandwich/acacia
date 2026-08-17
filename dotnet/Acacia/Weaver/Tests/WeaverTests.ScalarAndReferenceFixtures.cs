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

    /// Synthesize a post-generator game assembly whose one script carries a single
    /// serialized <c>System.String</c> field (tag 13, dynamic scalar) with a
    /// constructor initializer and a read+write site, plus the baked manifest naming
    /// it under <c>dynamicFields</c>. With <paramref name="withLdflda"/> a method
    /// takes the string field by address — the read-modify-writeback shape this
    /// stage rejects loudly.
    private static string BuildTier3StringFixtureAssembly(bool withLdflda)
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-tier3-" + Guid.NewGuid().ToString("N"));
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
        var scriptBaseDefinition = engine.MainModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBase = module.ImportReference(scriptBaseDefinition);
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(
                m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0));

        var greeter = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedGreeter",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase);
        module.Types.Add(greeter);

        var message = new FieldDefinition("Message", FieldAttributes.Public, module.TypeSystem.String);
        greeter.Fields.Add(message);

        // Constructor with a string field initializer (`public string Message = "hi";`)
        // in the store-before-base-call order the C# compiler emits.
        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        var ctorIl = ctor.Body.GetILProcessor();
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Ldstr, "hi");
        ctorIl.Emit(OpCodes.Stfld, message);
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        ctorIl.Emit(OpCodes.Ret);
        greeter.Methods.Add(ctor);

        // A read+write site: `Message = Message;`.
        var tick = new MethodDefinition("Tick", MethodAttributes.Public, module.TypeSystem.Void);
        var tickIl = tick.Body.GetILProcessor();
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, message);
        tickIl.Emit(OpCodes.Stfld, message);
        tickIl.Emit(OpCodes.Ret);
        greeter.Methods.Add(tick);

        if (withLdflda)
        {
            var grab = new MethodDefinition("Grab", MethodAttributes.Public, module.TypeSystem.Void);
            var grabIl = grab.Body.GetILProcessor();
            grabIl.Emit(OpCodes.Ldarg_0);
            grabIl.Emit(OpCodes.Ldflda, message);
            grabIl.Emit(OpCodes.Pop);
            grabIl.Emit(OpCodes.Ret);
            greeter.Methods.Add(grab);
        }

        // The baked manifest exactly as the source generator emits it: a string is a
        // dynamic scalar (kind 0) with value tag 13 under dynamicFields, carrying no
        // fixed blob field of its own.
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
                "{\"schemaVersion\":1,\"types\":[{\"fullName\":\"" + GreeterFqn + "\",\"typeId\":1,\"fixedFields\":[]," +
                "\"dynamicFields\":[{\"name\":\"Message\",\"memberPath\":[\"Message\"],\"kind\":0,\"elementTag\":0,\"keyTag\":0," +
                "\"valueTag\":13,\"hasInitializer\":true,\"defaultValue\":\"hi\"," +
                "\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}],\"aggregateFields\":[]}]}\n",
        };
        manifest.Fields.Add(json);

        WriteSchemaV1FixtureAssembly(assembly, dll);

        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    /// Synthesize a post-generator game assembly whose one script carries the three
    /// reference-field categories — an <c>AssetRef&lt;NodeAsset&gt;</c> (tag 17), a
    /// <c>Node</c> (tag 18), and a <c>Camera3D</c> component (tag 18) — a constructor
    /// initializer, and a read+write site per field, plus the baked manifest naming
    /// them. With <paramref name="withLdflda"/> a method takes the node ref by address.
    public enum Tier2ForeignIdentity
    {
        None,
        AssetRef,
        Node,
        Component,
    }

    private static string BuildTier2FixtureAssembly(
        bool withLdflda,
        Tier2ForeignIdentity foreignIdentity = Tier2ForeignIdentity.None)
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-tier2-" + Guid.NewGuid().ToString("N"));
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
            scriptBaseDefinition.Methods.Single(
                m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0));

        var mover = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedRefMover",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase);
        module.Types.Add(mover);

        TypeReference nodeType = module.ImportReference(engineModule.GetType("Acacia.Engine.Node"));
        TypeReference cameraType = module.ImportReference(engineModule.GetType("Acacia.Engine.Cameras3D.Camera3D"));
        TypeReference assetRefOpen = module.ImportReference(
            engineModule.GetType("Acacia.Engine.AssetRef`1"));
        if (foreignIdentity == Tier2ForeignIdentity.AssetRef)
        {
            var foreignAssetRef = new TypeDefinition(
                "Acacia.Engine",
                "AssetRef`1",
                TypeAttributes.Public | TypeAttributes.Sealed |
                TypeAttributes.SequentialLayout | TypeAttributes.BeforeFieldInit,
                module.ImportReference(typeof(ValueType)));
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
                module.TypeSystem.Object);
            module.Types.Add(foreignNode);
            nodeType = foreignNode;
        }
        if (foreignIdentity == Tier2ForeignIdentity.Component)
        {
            var foreignComponent = new TypeDefinition(
                "Acacia.Engine",
                "Component",
                TypeAttributes.Public | TypeAttributes.Class,
                module.TypeSystem.Object);
            var foreignCamera = new TypeDefinition(
                "Acacia.Engine.Cameras3D",
                "Camera3D",
                TypeAttributes.Public | TypeAttributes.Class,
                foreignComponent);
            module.Types.Add(foreignComponent);
            module.Types.Add(foreignCamera);
            cameraType = foreignCamera;
        }
        var assetRefInstance = new GenericInstanceType(assetRefOpen);
        assetRefInstance.GenericArguments.Add(
            module.ImportReference(engineModule.GetType("Acacia.Engine.NodeAsset")));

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
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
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
            module.TypeSystem.Object);
        module.Types.Add(manifest);
        var json = new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal | FieldAttributes.HasDefault,
            module.TypeSystem.String)
        {
            Constant =
                "{\"schemaVersion\":1,\"types\":[{\"fullName\":\"" + RefMoverFqn + "\",\"typeId\":1,\"fixedFields\":[" +
                "{\"name\":\"AssetField\",\"rustType\":\"test\",\"memberPath\":[\"AssetField\"],\"size\":16,\"align\":1,\"typeTag\":17,\"hasInitializer\":true,\"defaultValue\":null}," +
                "{\"name\":\"NodeField\",\"rustType\":\"test\",\"memberPath\":[\"NodeField\"],\"size\":16,\"align\":1,\"typeTag\":18,\"hasInitializer\":true,\"defaultValue\":null}," +
                "{\"name\":\"CameraField\",\"rustType\":\"test\",\"memberPath\":[\"CameraField\"],\"size\":16,\"align\":1,\"typeTag\":18,\"hasInitializer\":true,\"defaultValue\":null}]," +
                "\"dynamicFields\":[],\"aggregateFields\":[]}]}\n",
        };
        manifest.Fields.Add(json);

        WriteSchemaV1FixtureAssembly(assembly, dll);

        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    public enum ScalarAddressFlaw
    {
        None,
        RefLocal,
        RefReturn,
        RefCall,
        Interlocked,
        Branch,
        MultiAliasWrite,
        GenericOverload,
    }

    private static string BuildTier46ScalarAddressFixture(ScalarAddressFlaw flaw)
    {
        var dir = Path.Combine(
            Path.GetTempPath(), "acacia-weaver-tier46-address-" + Guid.NewGuid().ToString("N"));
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
        var scriptBaseDefinition = engine.MainModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBase = module.ImportReference(scriptBaseDefinition);
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(
                method => method.IsConstructor && !method.IsStatic && method.Parameters.Count == 0));

        var script = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "AddressScript",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase);
        module.Types.Add(script);

        var vectorType = module.ImportReference(typeof(System.Numerics.Vector3));
        var vectorCtor = module.ImportReference(
            typeof(System.Numerics.Vector3).GetConstructor(
                new[] { typeof(float), typeof(float), typeof(float) }));
        var x = module.ImportReference(typeof(System.Numerics.Vector3).GetField("X"));
        var y = module.ImportReference(typeof(System.Numerics.Vector3).GetField("Y"));
        var z = module.ImportReference(typeof(System.Numerics.Vector3).GetField("Z"));
        var toString = module.ImportReference(
            typeof(System.Numerics.Vector3).GetMethod(nameof(ToString), Type.EmptyTypes));
        var position = new FieldDefinition("Position", FieldAttributes.Public, vectorType);
        script.Fields.Add(position);

        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        var ctorIl = ctor.Body.GetILProcessor();
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Ldc_R4, 1f);
        ctorIl.Emit(OpCodes.Ldc_R4, 2f);
        ctorIl.Emit(OpCodes.Ldc_R4, 3f);
        ctorIl.Emit(OpCodes.Newobj, vectorCtor);
        ctorIl.Emit(OpCodes.Stfld, position);
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        ctorIl.Emit(OpCodes.Ret);
        script.Methods.Add(ctor);

        var setX = new MethodDefinition("SetX", MethodAttributes.Public, module.TypeSystem.Void);
        var setXIl = setX.Body.GetILProcessor();
        setXIl.Emit(OpCodes.Ldarg_0);
        setXIl.Emit(OpCodes.Ldflda, position);
        setXIl.Emit(OpCodes.Ldc_R4, 5f);
        setXIl.Emit(OpCodes.Stfld, x);
        setXIl.Emit(OpCodes.Ret);
        script.Methods.Add(setX);

        var addY = new MethodDefinition("AddY", MethodAttributes.Public, module.TypeSystem.Void);
        var addYIl = addY.Body.GetILProcessor();
        addYIl.Emit(OpCodes.Ldarg_0);
        addYIl.Emit(OpCodes.Ldflda, position);
        addYIl.Emit(OpCodes.Ldflda, y);
        addYIl.Emit(OpCodes.Dup);
        addYIl.Emit(OpCodes.Ldind_R4);
        addYIl.Emit(OpCodes.Ldc_R4, 2f);
        addYIl.Emit(OpCodes.Add);
        addYIl.Emit(OpCodes.Stind_R4);
        addYIl.Emit(OpCodes.Ret);
        script.Methods.Add(addY);

        var readZ = new MethodDefinition("ReadZ", MethodAttributes.Public, module.TypeSystem.Void);
        var readZIl = readZ.Body.GetILProcessor();
        readZIl.Emit(OpCodes.Ldarg_0);
        readZIl.Emit(OpCodes.Ldflda, position);
        readZIl.Emit(OpCodes.Ldfld, z);
        readZIl.Emit(OpCodes.Pop);
        readZIl.Emit(OpCodes.Ret);
        script.Methods.Add(readZ);

        var format = new MethodDefinition("Format", MethodAttributes.Public, module.TypeSystem.Void);
        var formatIl = format.Body.GetILProcessor();
        formatIl.Emit(OpCodes.Ldarg_0);
        formatIl.Emit(OpCodes.Ldflda, position);
        formatIl.Emit(OpCodes.Call, toString);
        formatIl.Emit(OpCodes.Pop);
        formatIl.Emit(OpCodes.Ret);
        script.Methods.Add(format);

        if (flaw != ScalarAddressFlaw.None)
        {
            var bad = new MethodDefinition(
                "BadAddressUse", MethodAttributes.Public, module.TypeSystem.Void);
            var badIl = bad.Body.GetILProcessor();

            switch (flaw)
            {
                case ScalarAddressFlaw.RefLocal:
                    bad.Body.InitLocals = true;
                    var address = new VariableDefinition(new ByReferenceType(vectorType));
                    bad.Body.Variables.Add(address);
                    badIl.Emit(OpCodes.Ldarg_0);
                    badIl.Emit(OpCodes.Ldflda, position);
                    badIl.Emit(OpCodes.Stloc, address);
                    badIl.Emit(OpCodes.Ldloc, address);
                    badIl.Emit(OpCodes.Pop);
                    break;

                case ScalarAddressFlaw.RefReturn:
                    bad.ReturnType = new ByReferenceType(vectorType);
                    badIl.Emit(OpCodes.Ldarg_0);
                    badIl.Emit(OpCodes.Ldflda, position);
                    badIl.Emit(OpCodes.Ret);
                    script.Methods.Add(bad);
                    bad = null;
                    break;

                case ScalarAddressFlaw.RefCall:
                    var mutate = new MethodDefinition(
                        "Mutate",
                        MethodAttributes.Private | MethodAttributes.Static,
                        module.TypeSystem.Void);
                    mutate.Parameters.Add(new ParameterDefinition(
                        "value", ParameterAttributes.None, new ByReferenceType(vectorType)));
                    var mutateIl = mutate.Body.GetILProcessor();
                    mutateIl.Emit(OpCodes.Ldarg_0);
                    mutateIl.Emit(OpCodes.Ldc_R4, 9f);
                    mutateIl.Emit(OpCodes.Stfld, x);
                    mutateIl.Emit(OpCodes.Ret);
                    script.Methods.Add(mutate);
                    badIl.Emit(OpCodes.Ldarg_0);
                    badIl.Emit(OpCodes.Ldflda, position);
                    badIl.Emit(OpCodes.Call, mutate);
                    break;

                case ScalarAddressFlaw.Interlocked:
                    var exchange = module.ImportReference(
                        typeof(System.Threading.Interlocked).GetMethod(
                            nameof(System.Threading.Interlocked.Exchange),
                            new[] { typeof(float).MakeByRefType(), typeof(float) }));
                    badIl.Emit(OpCodes.Ldarg_0);
                    badIl.Emit(OpCodes.Ldflda, position);
                    badIl.Emit(OpCodes.Ldflda, x);
                    badIl.Emit(OpCodes.Ldc_R4, 9f);
                    badIl.Emit(OpCodes.Call, exchange);
                    badIl.Emit(OpCodes.Pop);
                    break;

                case ScalarAddressFlaw.Branch:
                    var target = Instruction.Create(OpCodes.Ldfld, z);
                    badIl.Emit(OpCodes.Ldarg_0);
                    badIl.Emit(OpCodes.Ldflda, position);
                    badIl.Emit(OpCodes.Br_S, target);
                    badIl.Append(target);
                    badIl.Emit(OpCodes.Pop);
                    break;

                case ScalarAddressFlaw.MultiAliasWrite:
                    badIl.Emit(OpCodes.Ldarg_0);
                    badIl.Emit(OpCodes.Ldflda, position);
                    badIl.Emit(OpCodes.Dup);
                    badIl.Emit(OpCodes.Ldc_R4, 4f);
                    badIl.Emit(OpCodes.Stfld, x);
                    badIl.Emit(OpCodes.Ldc_R4, 5f);
                    badIl.Emit(OpCodes.Stfld, y);
                    break;

                case ScalarAddressFlaw.GenericOverload:
                    var fakeGeneric = new MethodReference(
                        nameof(ToString), module.TypeSystem.String, vectorType)
                    {
                        HasThis = true,
                    };
                    fakeGeneric.GenericParameters.Add(new GenericParameter("T", fakeGeneric));
                    var fakeCall = new GenericInstanceMethod(fakeGeneric);
                    fakeCall.GenericArguments.Add(module.TypeSystem.Int32);
                    badIl.Emit(OpCodes.Ldarg_0);
                    badIl.Emit(OpCodes.Ldflda, position);
                    badIl.Emit(OpCodes.Call, fakeCall);
                    badIl.Emit(OpCodes.Pop);
                    break;
            }

            if (bad is not null)
            {
                badIl.Emit(OpCodes.Ret);
                script.Methods.Add(bad);
            }
        }

        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        module.Types.Add(manifest);
        manifest.Fields.Add(new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal |
            FieldAttributes.HasDefault,
            module.TypeSystem.String)
        {
            Constant =
                "{\"schemaVersion\":1,\"types\":[{\"fullName\":" +
                "\"Acacia.Weaver.TestFixtures.AddressScript\",\"typeId\":1,\"fixedFields\":[" +
                "{\"name\":\"Position\",\"rustType\":\"test\",\"memberPath\":[\"Position\"],\"size\":12,\"align\":4,\"typeTag\":9," +
                "\"hasInitializer\":true,\"defaultValue\":[1,2,3]}]," +
                "\"dynamicFields\":[],\"aggregateFields\":[]}]}\n",
        });

        WriteSchemaV1FixtureAssembly(assembly, dll);
        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }
}
