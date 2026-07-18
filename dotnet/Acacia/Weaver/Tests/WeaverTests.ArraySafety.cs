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
    public void Tier46_rejects_array_replacement_during_index_evaluation()
    {
        var dll = BuildTier4ArrayFixtureAssembly(
            withLdelema: false,
            stringElement: false,
            withElementRmw: true,
            withIdentityReplacement: true);

        var ex = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("may replace array field", ex.Message);
        Assert.Contains(ArrayScriptFqn + ".Numbers", ex.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier46_rejects_unproven_external_call_during_array_capture()
    {
        var dll = BuildTier4ArrayFixtureAssembly(
            withLdelema: false,
            stringElement: false,
            withElementRmw: true,
            withUnprovenExternalCall: true);

        var ex = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("unproven external call", ex.Message);
        Assert.Contains(ArrayScriptFqn + ".Numbers", ex.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier46_rejects_uninspectable_same_module_call_during_array_capture()
    {
        var dll = BuildTier4ArrayFixtureAssembly(
            withLdelema: false,
            stringElement: false,
            withElementRmw: true,
            withUninspectableSameModuleCall: true);

        var ex = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("may replace array field", ex.Message);
        Assert.Contains("BodylessIndex", ex.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier46_array_address_fixtures_are_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        foreach (var dll in new[]
                 {
                     BuildTier4ArrayFixtureAssembly(
                         withLdelema: false,
                         stringElement: false,
                         withElementRmw: true),
                     BuildTier4ArrayFixtureAssembly(
                         withLdelema: false,
                         stringElement: false,
                         withReadonlyElementRead: true),
                 })
        {
            Weaver.Run(new WeaveOptions(dll, ReferencePaths));
            Assert.Empty(RunIlVerify(ilverify, dll));
        }
    }

    [Fact]
    public void Tier4_array_manifest_rejects_undefined_element_tag()
    {
        var dll = BuildTier4ArrayFixtureAssembly(
            withLdelema: false, stringElement: false, manifestElementTag: 23);
        var ex = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("unsupported element tag 23", ex.Message);
    }

    [Fact]
    public void Tier4_array_manifest_rejects_element_type_skew()
    {
        var dll = BuildTier4ArrayFixtureAssembly(
            withLdelema: false, stringElement: false, manifestElementTag: 13);
        var ex = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("compiled element type 'System.Int32'", ex.Message);
        Assert.Contains("maps to tag 1", ex.Message);
    }

    /// Synthesize a post-generator game assembly whose one script carries a single
    /// single-dimension array field (an <c>int[]</c> with tag-1 value elements, or a
    /// <c>string[]</c> with tag-13 string elements), a constructor initializer, a
    /// read/write/length site, and a whole-array reassignment, plus the baked manifest
    /// naming it under <c>dynamicFields</c> as a dynamic array (kind 1). With
    /// <paramref name="withLdelema"/> a method discards an escaped element address,
    /// which remains a loud error; bounded address reads and writes use the other
    /// fixture switches.
    private static string BuildTier4ArrayFixtureAssembly(
        bool withLdelema,
        bool stringElement,
        byte? manifestElementTag = null,
        bool withElementRmw = false,
        bool withReadonlyElementRead = false,
        bool withNoCheckAddress = false,
        bool withIdentityReplacement = false,
        bool withUnprovenExternalCall = false,
        bool withUninspectableSameModuleCall = false)
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-tier4-" + Guid.NewGuid().ToString("N"));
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

        var script = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedArrayScript",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase);
        module.Types.Add(script);

        TypeReference elementType = stringElement ? module.TypeSystem.String : module.TypeSystem.Int32;
        byte elementTag = stringElement ? (byte)13 : (byte)1;
        string fieldName = stringElement ? "Names" : "Numbers";
        var arrayType = new ArrayType(elementType);
        OpCode ldelem = stringElement ? OpCodes.Ldelem_Ref : OpCodes.Ldelem_I4;
        OpCode stelem = stringElement ? OpCodes.Stelem_Ref : OpCodes.Stelem_I4;

        var field = new FieldDefinition(fieldName, FieldAttributes.Public, arrayType);
        script.Fields.Add(field);

        // Constructor with an array field initializer (`public T[] Field = new T[3];`)
        // in the store-before-base-call order the C# compiler emits.
        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        var ctorIl = ctor.Body.GetILProcessor();
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Ldc_I4_3);
        ctorIl.Emit(OpCodes.Newarr, elementType);
        ctorIl.Emit(OpCodes.Stfld, field);
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        ctorIl.Emit(OpCodes.Ret);
        script.Methods.Add(ctor);

        // Read one element, write one element, read the length.
        var tick = new MethodDefinition("Tick", MethodAttributes.Public, module.TypeSystem.Void);
        var tickIl = tick.Body.GetILProcessor();
        // element read: `_ = Field[0];`
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, field);
        tickIl.Emit(OpCodes.Ldc_I4_0);
        tickIl.Emit(ldelem);
        tickIl.Emit(OpCodes.Pop);
        // element write: `Field[1] = <value>;`
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, field);
        tickIl.Emit(OpCodes.Ldc_I4_1);
        if (stringElement)
        {
            tickIl.Emit(OpCodes.Ldstr, "x");
        }
        else
        {
            tickIl.Emit(OpCodes.Ldc_I4_7);
        }
        tickIl.Emit(stelem);
        // length read: `_ = Field.Length;`
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, field);
        tickIl.Emit(OpCodes.Ldlen);
        tickIl.Emit(OpCodes.Conv_I4);
        tickIl.Emit(OpCodes.Pop);
        tickIl.Emit(OpCodes.Ret);
        script.Methods.Add(tick);

        // Whole-array reassignment in a non-constructor: `Field = new T[2];`.
        var replace = new MethodDefinition("Replace", MethodAttributes.Public, module.TypeSystem.Void);
        var replaceIl = replace.Body.GetILProcessor();
        replaceIl.Emit(OpCodes.Ldarg_0);
        replaceIl.Emit(OpCodes.Ldc_I4_2);
        replaceIl.Emit(OpCodes.Newarr, elementType);
        replaceIl.Emit(OpCodes.Stfld, field);
        replaceIl.Emit(OpCodes.Ret);
        script.Methods.Add(replace);

        if (withLdelema)
        {
            var grab = new MethodDefinition("Grab", MethodAttributes.Public, module.TypeSystem.Void);
            var grabIl = grab.Body.GetILProcessor();
            grabIl.Emit(OpCodes.Ldarg_0);
            grabIl.Emit(OpCodes.Ldfld, field);
            grabIl.Emit(OpCodes.Ldc_I4_0);
            grabIl.Emit(OpCodes.Ldelema, elementType);
            grabIl.Emit(OpCodes.Pop);
            grabIl.Emit(OpCodes.Ret);
            script.Methods.Add(grab);
        }

        if (withElementRmw)
        {
            if (stringElement)
            {
                throw new ArgumentException("element RMW fixture requires a value element");
            }

            MethodDefinition? replaceAndGetIndex = null;
            if (withIdentityReplacement)
            {
                replaceAndGetIndex = new MethodDefinition(
                    "ReplaceAndGetIndex", MethodAttributes.Private,
                    module.TypeSystem.Int32);
                var replaceIndexIl = replaceAndGetIndex.Body.GetILProcessor();
                replaceIndexIl.Emit(OpCodes.Ldarg_0);
                replaceIndexIl.Emit(OpCodes.Ldc_I4_1);
                replaceIndexIl.Emit(OpCodes.Newarr, elementType);
                replaceIndexIl.Emit(OpCodes.Stfld, field);
                replaceIndexIl.Emit(OpCodes.Ldc_I4_0);
                replaceIndexIl.Emit(OpCodes.Ret);
                script.Methods.Add(replaceAndGetIndex);
            }

            MethodDefinition? bodylessIndex = null;
            if (withUninspectableSameModuleCall)
            {
                bodylessIndex = new MethodDefinition(
                    "BodylessIndex",
                    MethodAttributes.Private | MethodAttributes.Static |
                    MethodAttributes.PInvokeImpl,
                    module.TypeSystem.Int32);
                script.Methods.Add(bodylessIndex);
            }

            // Compiler-real `Numbers[0] += 1`: ldelema produces the bounded
            // element address, dup keeps it for the final stind, and the read
            // drives the arithmetic value.
            var increment = new MethodDefinition(
                "IncrementElement", MethodAttributes.Public, module.TypeSystem.Void);
            var incrementIl = increment.Body.GetILProcessor();
            incrementIl.Emit(OpCodes.Ldarg_0);
            incrementIl.Emit(OpCodes.Ldfld, field);
            if (withUnprovenExternalCall)
            {
                var keepAlive = module.ImportReference(
                    typeof(GC).GetMethod(nameof(GC.KeepAlive), new[] { typeof(object) }));
                incrementIl.Emit(OpCodes.Ldarg_0);
                incrementIl.Emit(OpCodes.Call, keepAlive);
            }
            if (bodylessIndex is not null)
            {
                incrementIl.Emit(OpCodes.Call, bodylessIndex);
            }
            else if (replaceAndGetIndex is null)
            {
                incrementIl.Emit(OpCodes.Ldc_I4_0);
            }
            else
            {
                incrementIl.Emit(OpCodes.Ldarg_0);
                incrementIl.Emit(OpCodes.Call, replaceAndGetIndex);
            }
            incrementIl.Emit(OpCodes.Ldelema, elementType);
            incrementIl.Emit(OpCodes.Dup);
            incrementIl.Emit(OpCodes.Ldind_I4);
            incrementIl.Emit(OpCodes.Ldc_I4_1);
            incrementIl.Emit(OpCodes.Add);
            incrementIl.Emit(OpCodes.Stind_I4);
            incrementIl.Emit(OpCodes.Ret);
            script.Methods.Add(increment);
        }

        if (withReadonlyElementRead)
        {
            var read = new MethodDefinition(
                "ReadElementByAddress", MethodAttributes.Public, module.TypeSystem.Void);
            var readIl = read.Body.GetILProcessor();
            readIl.Emit(OpCodes.Ldarg_0);
            readIl.Emit(OpCodes.Ldfld, field);
            readIl.Emit(OpCodes.Ldc_I4_0);
            readIl.Emit(OpCodes.Readonly);
            readIl.Emit(OpCodes.Ldelema, elementType);
            readIl.Emit(OpCodes.Ldind_I4);
            readIl.Emit(OpCodes.Pop);
            readIl.Emit(OpCodes.Ret);
            script.Methods.Add(read);
        }

        if (withNoCheckAddress)
        {
            var read = new MethodDefinition(
                "ReadElementWithoutCheck", MethodAttributes.Public, module.TypeSystem.Void);
            var readIl = read.Body.GetILProcessor();
            readIl.Emit(OpCodes.Ldarg_0);
            readIl.Emit(OpCodes.Ldfld, field);
            readIl.Emit(OpCodes.Ldc_I4_0);
            readIl.Emit(OpCodes.No, (byte)4);
            readIl.Emit(OpCodes.Ldelema, elementType);
            readIl.Emit(OpCodes.Ldind_I4);
            readIl.Emit(OpCodes.Pop);
            readIl.Emit(OpCodes.Ret);
            script.Methods.Add(read);
        }

        // The baked manifest exactly as the source generator emits it: an array is a
        // dynamic array (kind 1) carrying its element tag under dynamicFields, with no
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
                "{\"schemaVersion\":1,\"types\":[{\"fullName\":\"" + ArrayScriptFqn + "\",\"typeId\":1,\"fixedFields\":[]," +
                "\"dynamicFields\":[{\"name\":\"" + fieldName + "\",\"memberPath\":[\"" + fieldName + "\"],\"kind\":1,\"elementTag\":" +
                (manifestElementTag ?? elementTag) +
                ",\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[]," +
                "\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}],\"aggregateFields\":[]}]}\n",
        };
        manifest.Fields.Add(json);

        WriteSchemaV1FixtureAssembly(assembly, dll);

        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }
}
