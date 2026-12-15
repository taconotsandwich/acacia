using Mono.Cecil;
using Mono.Cecil.Cil;
using static Acacia.Weaver.ShippedMetadata.ShippedMetadataCanonicalizer;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{
    private static string BuildTier47MathCollectionFixtureAssembly(
        byte arrayElementTag = 8,
        byte listElementTag = 9,
        byte dictionaryKeyTag = 10,
        byte dictionaryValueTag = 11,
        byte setElementTag = 11
    )
    {
        var dir = ScratchDirectory.Create("acacia-weaver-tier47-math-collections-");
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
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(method =>
                method.IsConstructor && !method.IsStatic && method.Parameters.Count == 0
            )
        );
        var script = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedMathCollectionScript",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            module.ImportReference(scriptBaseDefinition)
        );
        module.Types.Add(script);

        Type vector2Clr = typeof(System.Numerics.Vector2);
        Type vector3Clr = typeof(System.Numerics.Vector3);
        Type vector4Clr = typeof(System.Numerics.Vector4);
        Type quaternionClr = typeof(System.Numerics.Quaternion);
        Type listClr = typeof(List<System.Numerics.Vector3>);
        Type dictionaryClr = typeof(Dictionary<System.Numerics.Vector4, System.Numerics.Quaternion>);
        Type setClr = typeof(HashSet<System.Numerics.Quaternion>);

        TypeReference vector2Type = module.ImportReference(vector2Clr);
        TypeReference vector3Type = module.ImportReference(vector3Clr);
        TypeReference vector4Type = module.ImportReference(vector4Clr);
        TypeReference quaternionType = module.ImportReference(quaternionClr);
        TypeReference listType = module.ImportReference(listClr);
        TypeReference dictionaryType = module.ImportReference(dictionaryClr);
        TypeReference setType = module.ImportReference(setClr);

        var vector2Array = new FieldDefinition("V2Array", FieldAttributes.Public, new ArrayType(vector2Type));
        var vector3List = new FieldDefinition("V3List", FieldAttributes.Public, listType);
        var vector4ToQuaternion = new FieldDefinition("V4ToQuaternion", FieldAttributes.Public, dictionaryType);
        var quaternionSet = new FieldDefinition("QuaternionSet", FieldAttributes.Public, setType);
        script.Fields.Add(vector2Array);
        script.Fields.Add(vector3List);
        script.Fields.Add(vector4ToQuaternion);
        script.Fields.Add(quaternionSet);

        var listCtor = module.ImportReference(listClr.GetConstructor(Type.EmptyTypes)!);
        var dictionaryCtor = module.ImportReference(dictionaryClr.GetConstructor(Type.EmptyTypes)!);
        var setCtor = module.ImportReference(setClr.GetConstructor(Type.EmptyTypes)!);
        var listAdd = module.ImportReference(listClr.GetMethod("Add", new[] { vector3Clr })!);
        var dictionarySetItem = module.ImportReference(dictionaryClr.GetProperty("Item")!.SetMethod!);
        var setAdd = module.ImportReference(setClr.GetMethod("Add", new[] { quaternionClr })!);

        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public
                | MethodAttributes.HideBySig
                | MethodAttributes.SpecialName
                | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void
        );
        var ci = ctor.Body.GetILProcessor();
        ci.Emit(OpCodes.Ldarg_0);
        ci.Emit(OpCodes.Ldc_I4_2);
        ci.Emit(OpCodes.Newarr, vector2Type);
        ci.Emit(OpCodes.Stfld, vector2Array);
        ci.Emit(OpCodes.Ldarg_0);
        ci.Emit(OpCodes.Newobj, listCtor);
        ci.Emit(OpCodes.Stfld, vector3List);
        ci.Emit(OpCodes.Ldarg_0);
        ci.Emit(OpCodes.Newobj, dictionaryCtor);
        ci.Emit(OpCodes.Stfld, vector4ToQuaternion);
        ci.Emit(OpCodes.Ldarg_0);
        ci.Emit(OpCodes.Newobj, setCtor);
        ci.Emit(OpCodes.Stfld, quaternionSet);
        ci.Emit(OpCodes.Ldarg_0);
        ci.Emit(OpCodes.Call, scriptBaseCtor);
        ci.Emit(OpCodes.Ret);
        script.Methods.Add(ctor);

        var exercise = new MethodDefinition("Exercise", MethodAttributes.Public, module.TypeSystem.Void);
        exercise.Body.InitLocals = true;
        var vector2 = new VariableDefinition(vector2Type);
        var vector3 = new VariableDefinition(vector3Type);
        var vector4 = new VariableDefinition(vector4Type);
        var quaternion = new VariableDefinition(quaternionType);
        exercise.Body.Variables.Add(vector2);
        exercise.Body.Variables.Add(vector3);
        exercise.Body.Variables.Add(vector4);
        exercise.Body.Variables.Add(quaternion);
        var ei = exercise.Body.GetILProcessor();
        foreach (
            (VariableDefinition local, TypeReference localType) in new[]
            {
                (vector2, vector2Type),
                (vector3, vector3Type),
                (vector4, vector4Type),
                (quaternion, quaternionType),
            }
        )
        {
            ei.Emit(OpCodes.Ldloca, local);
            ei.Emit(OpCodes.Initobj, localType);
        }

        ei.Emit(OpCodes.Ldarg_0);
        ei.Emit(OpCodes.Ldfld, vector2Array);
        ei.Emit(OpCodes.Ldc_I4_0);
        ei.Emit(OpCodes.Ldelem_Any, vector2Type);
        ei.Emit(OpCodes.Pop);
        ei.Emit(OpCodes.Ldarg_0);
        ei.Emit(OpCodes.Ldfld, vector2Array);
        ei.Emit(OpCodes.Ldc_I4_1);
        ei.Emit(OpCodes.Ldloc, vector2);
        ei.Emit(OpCodes.Stelem_Any, vector2Type);
        ei.Emit(OpCodes.Ldarg_0);
        ei.Emit(OpCodes.Ldfld, vector2Array);
        ei.Emit(OpCodes.Ldlen);
        ei.Emit(OpCodes.Conv_I4);
        ei.Emit(OpCodes.Pop);

        ei.Emit(OpCodes.Ldarg_0);
        ei.Emit(OpCodes.Ldfld, vector3List);
        ei.Emit(OpCodes.Ldloc, vector3);
        ei.Emit(OpCodes.Callvirt, listAdd);

        ei.Emit(OpCodes.Ldarg_0);
        ei.Emit(OpCodes.Ldfld, vector4ToQuaternion);
        ei.Emit(OpCodes.Ldloc, vector4);
        ei.Emit(OpCodes.Ldloc, quaternion);
        ei.Emit(OpCodes.Callvirt, dictionarySetItem);

        ei.Emit(OpCodes.Ldarg_0);
        ei.Emit(OpCodes.Ldfld, quaternionSet);
        ei.Emit(OpCodes.Ldloc, quaternion);
        ei.Emit(OpCodes.Callvirt, setAdd);
        ei.Emit(OpCodes.Pop);
        ei.Emit(OpCodes.Ret);
        script.Methods.Add(exercise);

        var replace = new MethodDefinition("Replace", MethodAttributes.Public, module.TypeSystem.Void);
        var ri = replace.Body.GetILProcessor();
        ri.Emit(OpCodes.Ldarg_0);
        ri.Emit(OpCodes.Ldc_I4_1);
        ri.Emit(OpCodes.Newarr, vector2Type);
        ri.Emit(OpCodes.Stfld, vector2Array);
        ri.Emit(OpCodes.Ldarg_0);
        ri.Emit(OpCodes.Newobj, listCtor);
        ri.Emit(OpCodes.Stfld, vector3List);
        ri.Emit(OpCodes.Ldarg_0);
        ri.Emit(OpCodes.Newobj, dictionaryCtor);
        ri.Emit(OpCodes.Stfld, vector4ToQuaternion);
        ri.Emit(OpCodes.Ldarg_0);
        ri.Emit(OpCodes.Newobj, setCtor);
        ri.Emit(OpCodes.Stfld, quaternionSet);
        ri.Emit(OpCodes.Ret);
        script.Methods.Add(replace);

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
                    + ",\"types\":[{\"fullName\":\""
                    + MathCollectionScriptFqn
                    + "\",\"typeId\":1,\"fixedFields\":[],\"dynamicFields\":["
                    + "{\"name\":\"V2Array\",\"memberPath\":[\"V2Array\"],\"kind\":1,\"elementTag\":"
                    + arrayElementTag
                    + ",\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\""
                    + "keyLayout\":[],\"valueLayout\":[]},"
                    + "{\"name\":\"V3List\",\"memberPath\":[\"V3List\"],\"kind\":2,\"elementTag\":"
                    + listElementTag
                    + ",\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\""
                    + "keyLayout\":[],\"valueLayout\":[]},"
                    + "{\"name\":\"V4ToQuaternion\",\"memberPath\":[\"V4ToQuaternion\"],\"kind\":3,\"elementTag\":0,\""
                    + "keyTag\":"
                    + dictionaryKeyTag
                    + ",\"valueTag\":"
                    + dictionaryValueTag
                    + ",\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\""
                    + "valueLayout\":[]},"
                    + "{\"name\":\"QuaternionSet\",\"memberPath\":[\"QuaternionSet\"],\"kind\":4,\"elementTag\":"
                    + setElementTag
                    + ",\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\""
                    + "keyLayout\":[],\"valueLayout\":[]}],\"aggregateFields\":[]}] }",
            }
        );

        WriteFixtureAssembly(assembly, dll);
        File.Copy(Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"), Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }
}
