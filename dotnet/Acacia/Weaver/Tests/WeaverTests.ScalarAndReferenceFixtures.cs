using Mono.Cecil;
using Mono.Cecil.Cil;
using static Acacia.Weaver.ShippedMetadata.ShippedMetadataCanonicalizer;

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
        var dir = ScratchDirectory.Create("acacia-weaver-tier3-");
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
        var scriptBaseDefinition = engine.MainModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBase = module.ImportReference(scriptBaseDefinition);
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0)
        );

        var greeter = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedGreeter",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase
        );
        module.Types.Add(greeter);

        var message = new FieldDefinition("Message", FieldAttributes.Public, module.TypeSystem.String);
        greeter.Fields.Add(message);

        // Constructor with a string field initializer (`public string Message = "hi";`)
        // in the store-before-base-call order the C# compiler emits.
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
                + GreeterFqn
                + "\",\"typeId\":1,\"fixedFields\":[],"
                + "\"dynamicFields\":[{\"name\":\"Message\",\"memberPath\":[\"Message\"],\"kind\":0,\"elementTag\":0,\""
                + "keyTag\":0,"
                + "\"valueTag\":13,\"hasInitializer\":true,\"defaultValue\":\"hi\","
                + "\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}],\"aggregateFields\":[]}]}\n",
        };
        manifest.Fields.Add(json);

        WriteFixtureAssembly(assembly, dll);

        File.Copy(Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"), Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    private static string BuildTier46ScalarAddressFixture(ScalarAddressFlaw flaw)
    {
        var dir = ScratchDirectory.Create("acacia-weaver-tier46-address-");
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
        var scriptBaseDefinition = engine.MainModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBase = module.ImportReference(scriptBaseDefinition);
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(method =>
                method.IsConstructor && !method.IsStatic && method.Parameters.Count == 0
            )
        );

        var script = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "AddressScript",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase
        );
        module.Types.Add(script);

        var vectorType = module.ImportReference(typeof(System.Numerics.Vector3));
        var vectorCtor = module.ImportReference(
            typeof(System.Numerics.Vector3).GetConstructor(new[] { typeof(float), typeof(float), typeof(float) })
        );
        var x = module.ImportReference(typeof(System.Numerics.Vector3).GetField("X"));
        var y = module.ImportReference(typeof(System.Numerics.Vector3).GetField("Y"));
        var z = module.ImportReference(typeof(System.Numerics.Vector3).GetField("Z"));
        var toString = module.ImportReference(
            typeof(System.Numerics.Vector3).GetMethod(nameof(ToString), Type.EmptyTypes)
        );
        var position = new FieldDefinition("Position", FieldAttributes.Public, vectorType);
        script.Fields.Add(position);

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
            var bad = new MethodDefinition("BadAddressUse", MethodAttributes.Public, module.TypeSystem.Void);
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
                        module.TypeSystem.Void
                    );
                    mutate.Parameters.Add(
                        new ParameterDefinition("value", ParameterAttributes.None, new ByReferenceType(vectorType))
                    );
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
                            new[] { typeof(float).MakeByRefType(), typeof(float) }
                        )
                    );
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
                    var fakeGeneric = new MethodReference(nameof(ToString), module.TypeSystem.String, vectorType)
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
            module.TypeSystem.Object
        );
        module.Types.Add(manifest);
        manifest.Fields.Add(
            new FieldDefinition(
                "Json",
                FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal | FieldAttributes.HasDefault,
                module.TypeSystem.String
            )
            {
                Constant =
                    "{\"schemaVersion\":"
                    + EcsManifestSchema
                    + ",\"types\":[{\"fullName\":"
                    + "\"Acacia.Weaver.TestFixtures.AddressScript\",\"typeId\":1,\"fixedFields\":["
                    + "{\"name\":\"Position\",\"rustType\":\"test\",\"memberPath\":[\"Position\"],\"size\":12,\"align\""
                    + ":4,\"typeTag\":9,"
                    + "\"hasInitializer\":true,\"defaultValue\":[1,2,3]}],"
                    + "\"dynamicFields\":[],\"aggregateFields\":[]}]}\n",
            }
        );

        WriteFixtureAssembly(assembly, dll);
        File.Copy(Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"), Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }
}
