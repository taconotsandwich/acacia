using Mono.Cecil;
using Mono.Cecil.Cil;
using Xunit;
using static Acacia.Weaver.ShippedMetadata.ShippedMetadataCanonicalizer;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{
    /// Synthesize the post-generator game-assembly shape described above. With
    /// <paramref name="withLdflda"/> an extra method takes the woven field by
    /// address — the read-modify-writeback shape this stage must reject loudly.
    private static string BuildTier1FixtureAssembly(
        bool withLdflda,
        bool withConstructorBodyWrite = false,
        bool withConstructorHelperWrite = false,
        bool withForeignConstructorWrite = false,
        bool withCrossInstanceConstructorWrite = false,
        bool withDelegatingConstructorWrite = false,
        bool withDerivedConstructorAccess = false,
        bool withSelfAliasWrite = false,
        bool withStaticHelperWrite = false,
        bool withOtherHelperCall = false,
        bool withOtherThenThisHelperCalls = false,
        bool withExternalStaticHelperWrite = false,
        bool withInterfaceDispatch = false,
        bool withImmediateDelegate = false,
        bool withDeferredDelegate = false,
        bool withExtendedValueTags = false,
        byte speedTag = 0,
        int speedSize = 4,
        int speedAlign = 4
    )
    {
        var dir = ScratchDirectory.Create("acacia-weaver-tier1-");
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

        var mover = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedMover",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase
        );
        module.Types.Add(mover);

        var speed = new FieldDefinition("Speed", FieldAttributes.Public, module.TypeSystem.Single);
        mover.Fields.Add(speed);
        if (withExtendedValueTags)
        {
            mover.Fields.Add(new FieldDefinition("Bias", FieldAttributes.Public, module.TypeSystem.SByte));
            mover.Fields.Add(new FieldDefinition("Capacity", FieldAttributes.Public, module.TypeSystem.UInt16));
            mover.Fields.Add(new FieldDefinition("Marker", FieldAttributes.Public, module.TypeSystem.Char));
        }

        // Constructor with a field initializer, in the store-before-base-call
        // order the C# compiler emits: `public float Speed = 10f;`.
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
        ctorIl.Emit(OpCodes.Ldc_R4, 10f);
        ctorIl.Emit(OpCodes.Stfld, speed);
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        if (withConstructorBodyWrite)
        {
            ctorIl.Emit(OpCodes.Ldarg_0);
            ctorIl.Emit(OpCodes.Ldc_R4, 20f);
            ctorIl.Emit(OpCodes.Stfld, speed);
        }
        MethodDefinition? initialize = null;
        if (withConstructorHelperWrite)
        {
            initialize = new MethodDefinition(
                "Initialize",
                MethodAttributes.Private | MethodAttributes.HideBySig,
                module.TypeSystem.Void
            );
            var initializeIl = initialize.Body.GetILProcessor();
            initializeIl.Emit(OpCodes.Ldarg_0);
            initializeIl.Emit(OpCodes.Ldc_R4, 20f);
            initializeIl.Emit(OpCodes.Stfld, speed);
            initializeIl.Emit(OpCodes.Ret);
            mover.Methods.Add(initialize);

            ctorIl.Emit(OpCodes.Ldarg_0);
            ctorIl.Emit(OpCodes.Call, initialize);
        }
        if (withSelfAliasWrite)
        {
            ctor.Body.InitLocals = true;
            var self = new VariableDefinition(mover);
            ctor.Body.Variables.Add(self);
            ctorIl.Emit(OpCodes.Ldarg_0);
            ctorIl.Emit(OpCodes.Stloc, self);
            ctorIl.Emit(OpCodes.Ldloc, self);
            ctorIl.Emit(OpCodes.Ldc_R4, 20f);
            ctorIl.Emit(OpCodes.Stfld, speed);
        }
        if (withStaticHelperWrite)
        {
            var staticHelper = new MethodDefinition(
                "InitializeStatic",
                MethodAttributes.Private | MethodAttributes.Static | MethodAttributes.HideBySig,
                module.TypeSystem.Void
            );
            staticHelper.Parameters.Add(new ParameterDefinition("target", ParameterAttributes.None, mover));
            var helperIl = staticHelper.Body.GetILProcessor();
            helperIl.Emit(OpCodes.Ldarg_0);
            helperIl.Emit(OpCodes.Ldc_R4, 20f);
            helperIl.Emit(OpCodes.Stfld, speed);
            helperIl.Emit(OpCodes.Ret);
            mover.Methods.Add(staticHelper);
            ctorIl.Emit(OpCodes.Ldarg_0);
            ctorIl.Emit(OpCodes.Call, staticHelper);
        }
        if (withImmediateDelegate || withDeferredDelegate)
        {
            var callback = new MethodDefinition(
                "<.ctor>b__0_0",
                MethodAttributes.Private | MethodAttributes.HideBySig,
                module.TypeSystem.Void
            );
            var callbackIl = callback.Body.GetILProcessor();
            callbackIl.Emit(OpCodes.Ldarg_0);
            callbackIl.Emit(OpCodes.Ldc_R4, 20f);
            callbackIl.Emit(OpCodes.Stfld, speed);
            callbackIl.Emit(OpCodes.Ret);
            mover.Methods.Add(callback);
            var actionCtor = module.ImportReference(
                typeof(Action).GetConstructor(new[] { typeof(object), typeof(IntPtr) })
            );
            if (withImmediateDelegate)
            {
                ctorIl.Emit(OpCodes.Ldarg_0);
                ctorIl.Emit(OpCodes.Ldftn, callback);
                ctorIl.Emit(OpCodes.Newobj, actionCtor);
                ctorIl.Emit(OpCodes.Callvirt, module.ImportReference(typeof(Action).GetMethod("Invoke")));
            }
            else
            {
                var callbackField = new FieldDefinition(
                    "Callback",
                    FieldAttributes.Private,
                    module.ImportReference(typeof(Action))
                );
                mover.Fields.Add(callbackField);
                ctorIl.Emit(OpCodes.Ldarg_0);
                ctorIl.Emit(OpCodes.Ldarg_0);
                ctorIl.Emit(OpCodes.Ldftn, callback);
                ctorIl.Emit(OpCodes.Newobj, actionCtor);
                ctorIl.Emit(OpCodes.Stfld, callbackField);
            }
        }
        ctorIl.Emit(OpCodes.Ret);
        mover.Methods.Add(ctor);

        if (withCrossInstanceConstructorWrite)
        {
            var crossCtor = new MethodDefinition(
                ".ctor",
                MethodAttributes.Public
                    | MethodAttributes.HideBySig
                    | MethodAttributes.SpecialName
                    | MethodAttributes.RTSpecialName,
                module.TypeSystem.Void
            );
            crossCtor.Parameters.Add(new ParameterDefinition("other", ParameterAttributes.None, mover));
            var crossIl = crossCtor.Body.GetILProcessor();
            crossIl.Emit(OpCodes.Ldarg_0);
            crossIl.Emit(OpCodes.Ldc_R4, 10f);
            crossIl.Emit(OpCodes.Stfld, speed);
            crossIl.Emit(OpCodes.Ldarg_0);
            crossIl.Emit(OpCodes.Call, scriptBaseCtor);
            crossIl.Emit(OpCodes.Ldarg_1);
            crossIl.Emit(OpCodes.Ldc_R4, 20f);
            crossIl.Emit(OpCodes.Stfld, speed);
            crossIl.Emit(OpCodes.Ret);
            mover.Methods.Add(crossCtor);
        }

        if (withOtherHelperCall || withOtherThenThisHelperCalls)
        {
            var helper = new MethodDefinition(
                "InitializeOther",
                MethodAttributes.Public | MethodAttributes.HideBySig,
                module.TypeSystem.Void
            );
            var helperIl = helper.Body.GetILProcessor();
            helperIl.Emit(OpCodes.Ldarg_0);
            helperIl.Emit(OpCodes.Ldc_R4, 20f);
            helperIl.Emit(OpCodes.Stfld, speed);
            helperIl.Emit(OpCodes.Ret);
            mover.Methods.Add(helper);

            var otherCtor = new MethodDefinition(
                ".ctor",
                MethodAttributes.Public
                    | MethodAttributes.HideBySig
                    | MethodAttributes.SpecialName
                    | MethodAttributes.RTSpecialName,
                module.TypeSystem.Void
            );
            otherCtor.Parameters.Add(new ParameterDefinition("other", ParameterAttributes.None, mover));
            var otherIl = otherCtor.Body.GetILProcessor();
            otherIl.Emit(OpCodes.Ldarg_0);
            otherIl.Emit(OpCodes.Ldc_R4, 10f);
            otherIl.Emit(OpCodes.Stfld, speed);
            otherIl.Emit(OpCodes.Ldarg_0);
            otherIl.Emit(OpCodes.Call, scriptBaseCtor);
            otherIl.Emit(OpCodes.Ldarg_1);
            otherIl.Emit(OpCodes.Call, helper);
            if (withOtherThenThisHelperCalls)
            {
                otherIl.Emit(OpCodes.Ldarg_0);
                otherIl.Emit(OpCodes.Call, helper);
            }
            otherIl.Emit(OpCodes.Ret);
            mover.Methods.Add(otherCtor);
        }

        if (withExternalStaticHelperWrite)
        {
            var helpers = new TypeDefinition(
                "Acacia.Weaver.TestFixtures",
                "ExternalHelpers",
                TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
                module.TypeSystem.Object
            );
            module.Types.Add(helpers);
            var apply = new MethodDefinition(
                "Apply",
                MethodAttributes.Public | MethodAttributes.Static | MethodAttributes.HideBySig,
                module.TypeSystem.Void
            );
            apply.Parameters.Add(new ParameterDefinition("target", ParameterAttributes.None, mover));
            var applyIl = apply.Body.GetILProcessor();
            applyIl.Emit(OpCodes.Ldarg_0);
            applyIl.Emit(OpCodes.Ldc_R4, 20f);
            applyIl.Emit(OpCodes.Stfld, speed);
            applyIl.Emit(OpCodes.Ret);
            helpers.Methods.Add(apply);

            ctorIl.InsertBefore(ctorIl.Body.Instructions.Last(), Instruction.Create(OpCodes.Ldarg_0));
            ctorIl.InsertBefore(ctorIl.Body.Instructions.Last(), Instruction.Create(OpCodes.Call, apply));
        }

        if (withInterfaceDispatch)
        {
            var initializer = new TypeDefinition(
                "Acacia.Weaver.TestFixtures",
                "IInitializer",
                TypeAttributes.Public | TypeAttributes.Interface | TypeAttributes.Abstract,
                module.TypeSystem.Object
            );
            module.Types.Add(initializer);
            var interfaceInitialize = new MethodDefinition(
                "Initialize",
                MethodAttributes.Public
                    | MethodAttributes.Abstract
                    | MethodAttributes.Virtual
                    | MethodAttributes.NewSlot,
                module.TypeSystem.Void
            );
            initializer.Methods.Add(interfaceInitialize);
            mover.Interfaces.Add(new InterfaceImplementation(initializer));

            var implementation = new MethodDefinition(
                "Initialize",
                MethodAttributes.Public
                    | MethodAttributes.Virtual
                    | MethodAttributes.Final
                    | MethodAttributes.NewSlot
                    | MethodAttributes.HideBySig,
                module.TypeSystem.Void
            );
            var implementationIl = implementation.Body.GetILProcessor();
            implementationIl.Emit(OpCodes.Ldarg_0);
            implementationIl.Emit(OpCodes.Ldc_R4, 20f);
            implementationIl.Emit(OpCodes.Stfld, speed);
            implementationIl.Emit(OpCodes.Ret);
            implementation.Overrides.Add(interfaceInitialize);
            mover.Methods.Add(implementation);

            ctorIl.InsertBefore(ctorIl.Body.Instructions.Last(), Instruction.Create(OpCodes.Ldarg_0));
            ctorIl.InsertBefore(
                ctorIl.Body.Instructions.Last(),
                Instruction.Create(OpCodes.Callvirt, interfaceInitialize)
            );
        }

        if (withDelegatingConstructorWrite)
        {
            var delegatingCtor = new MethodDefinition(
                ".ctor",
                MethodAttributes.Public
                    | MethodAttributes.HideBySig
                    | MethodAttributes.SpecialName
                    | MethodAttributes.RTSpecialName,
                module.TypeSystem.Void
            );
            delegatingCtor.Parameters.Add(
                new ParameterDefinition("value", ParameterAttributes.None, module.TypeSystem.Int32)
            );
            var delegatingIl = delegatingCtor.Body.GetILProcessor();
            delegatingIl.Emit(OpCodes.Ldarg_0);
            delegatingIl.Emit(OpCodes.Call, ctor);
            delegatingIl.Emit(OpCodes.Ldarg_0);
            delegatingIl.Emit(OpCodes.Ldarg_1);
            delegatingIl.Emit(OpCodes.Conv_R4);
            delegatingIl.Emit(OpCodes.Stfld, speed);
            delegatingIl.Emit(OpCodes.Ret);
            mover.Methods.Add(delegatingCtor);
        }

        if (withDerivedConstructorAccess)
        {
            var derived = new TypeDefinition(
                "Acacia.Weaver.TestFixtures",
                "DerivedMover",
                TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
                mover
            );
            module.Types.Add(derived);
            var derivedCtor = new MethodDefinition(
                ".ctor",
                MethodAttributes.Public
                    | MethodAttributes.HideBySig
                    | MethodAttributes.SpecialName
                    | MethodAttributes.RTSpecialName,
                module.TypeSystem.Void
            );
            var derivedIl = derivedCtor.Body.GetILProcessor();
            derivedIl.Emit(OpCodes.Ldarg_0);
            derivedIl.Emit(OpCodes.Call, ctor);
            derivedIl.Emit(OpCodes.Ldarg_0);
            derivedIl.Emit(OpCodes.Ldfld, speed);
            derivedIl.Emit(OpCodes.Pop);
            derivedIl.Emit(OpCodes.Ldarg_0);
            derivedIl.Emit(OpCodes.Ldc_R4, 20f);
            derivedIl.Emit(OpCodes.Stfld, speed);
            derivedIl.Emit(OpCodes.Ret);
            derived.Methods.Add(derivedCtor);
        }

        if (withForeignConstructorWrite)
        {
            var writer = new TypeDefinition(
                "Acacia.Weaver.TestFixtures",
                "ForeignWriter",
                TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
                module.TypeSystem.Object
            );
            module.Types.Add(writer);
            var writerCtor = new MethodDefinition(
                ".ctor",
                MethodAttributes.Public
                    | MethodAttributes.HideBySig
                    | MethodAttributes.SpecialName
                    | MethodAttributes.RTSpecialName,
                module.TypeSystem.Void
            );
            writerCtor.Parameters.Add(new ParameterDefinition("target", ParameterAttributes.None, mover));
            var writerIl = writerCtor.Body.GetILProcessor();
            writerIl.Emit(OpCodes.Ldarg_0);
            writerIl.Emit(OpCodes.Call, module.ImportReference(typeof(object).GetConstructor(Type.EmptyTypes)));
            writerIl.Emit(OpCodes.Ldarg_1);
            writerIl.Emit(OpCodes.Ldc_R4, 20f);
            writerIl.Emit(OpCodes.Stfld, speed);
            writerIl.Emit(OpCodes.Ret);
            writer.Methods.Add(writerCtor);
        }

        // A read+write site: `Speed = Speed + 1f;`.
        var tick = new MethodDefinition("Tick", MethodAttributes.Public, module.TypeSystem.Void);
        var tickIl = tick.Body.GetILProcessor();
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, speed);
        tickIl.Emit(OpCodes.Ldc_R4, 1f);
        tickIl.Emit(OpCodes.Add);
        tickIl.Emit(OpCodes.Stfld, speed);
        tickIl.Emit(OpCodes.Ret);
        mover.Methods.Add(tick);

        if (withLdflda)
        {
            var grab = new MethodDefinition("Grab", MethodAttributes.Public, module.TypeSystem.Void);
            var grabIl = grab.Body.GetILProcessor();
            grabIl.Emit(OpCodes.Ldarg_0);
            grabIl.Emit(OpCodes.Ldflda, speed);
            grabIl.Emit(OpCodes.Pop);
            grabIl.Emit(OpCodes.Ret);
            mover.Methods.Add(grab);
        }

        // The baked manifest exactly as the source generator emits it (float:
        // size 4, align 4, type tag 0).
        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object
        );
        module.Types.Add(manifest);
        string extendedFields = withExtendedValueTags
            ? ",{\"name\":\"Bias\",\"rustType\":\"test\",\"memberPath\":[\"Bias\"],\"size\":1,\"align\":1,\"typeTag\":"
                + "13,\"hasInitializer\":false,\"defaultValue\":0}"
                + ",{\"name\":\"Capacity\",\"rustType\":\"test\",\"memberPath\":[\"Capacity\"],\"size\":2,\"align\":2,"
                + "\"typeTag\":14,\"hasInitializer\":false,\"defaultValue\":0}"
                + ",{\"name\":\"Marker\",\"rustType\":\"test\",\"memberPath\":[\"Marker\"],\"size\":2,\"align\":2,\""
                + "typeTag\":15,\"hasInitializer\":false,\"defaultValue\":0}"
            : string.Empty;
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
                + MoverFqn
                + "\",\"typeId\":1,"
                + "\"fixedFields\":[{\"name\":\"Speed\",\"rustType\":\"test\",\"memberPath\":[\"Speed\"],\"size\":"
                + speedSize
                + ",\"align\":"
                + speedAlign
                + ",\"typeTag\":"
                + speedTag
                + ",\"hasInitializer\":true,\"defaultValue\":10.0}"
                + extendedFields
                + "],\"dynamicFields\":[],\"aggregateFields\":[]}]}",
        };
        manifest.Fields.Add(json);

        WriteFixtureAssembly(assembly, dll);

        // Mirror a real game output layout: the engine sits next to the game
        // assembly, so ILVerify's assembly-directory reference glob resolves it.
        File.Copy(Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"), Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    // ------------------------------------------------------------------
    // Tier 4 — List<T> field is rewritten onto the live AcaciaScriptList<T>
    // view (member redirect, foreach retype, interface/LINQ escape, whole-list
    // assignment → set-all, loud diagnostics for the unweavable shapes)
    // ------------------------------------------------------------------

    private const string ListScriptFqn = "Acacia.Weaver.TestFixtures.SynthesizedListScript";

    private enum ListFixtureFlaw
    {
        None,
        UnsupportedMember,
        ConcreteSink,
        Ldflda,
        ObjectEscape,
        MixedEnumeratorProducer,
        MixedCompoundLocal,
        CompoundLocalAddress,
    }

    /// A call/newobj whose receiver-or-return type is the concrete BCL
    /// <c>List&lt;T&gt;</c> or its struct enumerator — none may survive the weave.
    private static bool CallTargetsList(Instruction instruction) =>
        (
            instruction.OpCode == OpCodes.Call
            || instruction.OpCode == OpCodes.Callvirt
            || instruction.OpCode == OpCodes.Newobj
        )
        && instruction.Operand is MethodReference reference
        && reference.DeclaringType?.Resolve()?.FullName
            is "System.Collections.Generic.List`1"
                or "System.Collections.Generic.List`1/Enumerator";

    [Fact]
    public void Tier4_weave_rewrites_value_list_field_to_live_view()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.None, stringElement: false);
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(ListScriptFqn);

        // The list field is gone and, like an array, no same-named property replaced
        // it: access is redirected onto the live view in place.
        Assert.DoesNotContain(type.Fields, f => f.Name == "Values");
        Assert.DoesNotContain(type.Properties, p => p.Name == "Values");

        // The per-field shim getter + set-all forwarder + instance shim cache.
        var getter = Assert.Single(type.Methods, m => m.Name == "<Values>k__ListShim");
        var setAll = Assert.Single(type.Methods, m => m.Name == "<Values>k__ListSetAll");
        Assert.Single(type.Fields, f => f.Name == "<Values>k__ListShimCache");

        // The getter lazily binds the view via CreateListShim; the set-all forwarder
        // routes a whole-list assignment through the fixed-width value helper.
        Assert.Equal(1, CountCalls(getter.Body.Instructions, "CreateListShim"));
        Assert.Equal(1, CountCalls(setAll.Body.Instructions, "WriteWholeListValue"));
        Assert.Equal(0, CountCalls(setAll.Body.Instructions, "WriteWholeListStrings"));

        // Tick's seven member sites: every ldfld became a shim-getter call, every
        // List<T> member call was redirected to the identically-named view member, and
        // no managed list materialization or List<T> call survives.
        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(tick.Body.Instructions, i => i.OpCode == OpCodes.Ldfld);
        Assert.DoesNotContain(tick.Body.Instructions, CallTargetsList);
        Assert.Equal(7, CountCalls(tick.Body.Instructions, "<Values>k__ListShim"));
        foreach (var member in new[] { "Add", "get_Count", "get_Item", "set_Item", "Contains", "Clear", "ToArray" })
        {
            Assert.Equal(1, CountCalls(tick.Body.Instructions, member));
        }

        // foreach: the GetEnumerator call is redirected, the struct-enumerator local is
        // retyped to the view's enumerator, and no List<T>(/Enumerator) call remains.
        var loop = type.Methods.Single(m => m.Name == "Loop");
        Assert.DoesNotContain(loop.Body.Instructions, i => i.OpCode == OpCodes.Ldfld);
        Assert.DoesNotContain(loop.Body.Instructions, CallTargetsList);
        Assert.Equal(1, CountCalls(loop.Body.Instructions, "<Values>k__ListShim"));
        Assert.Contains(loop.Body.Variables, v =>
            v.VariableType.Resolve()?.FullName == "Acacia.Engine.CompilerServices.AcaciaScriptList`1/Enumerator"
        );

        // A whole-list assignment (`Values = new List<int>()`) and a null assignment
        // both become set-all forwarder calls, not stfld.
        var replace = type.Methods.Single(m => m.Name == "Replace");
        Assert.DoesNotContain(replace.Body.Instructions, i => i.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<Values>k__ListSetAll"));
        var setNull = type.Methods.Single(m => m.Name == "SetNull");
        Assert.DoesNotContain(setNull.Body.Instructions, i => i.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(setNull.Body.Instructions, "<Values>k__ListSetAll"));

        // Used through an IEnumerable<T> sink the list stays a live view: the ldfld
        // became a shim getter and the sink call was left untouched (no copy).
        var escape = type.Methods.Single(m => m.Name == "Escape");
        Assert.DoesNotContain(escape.Body.Instructions, i => i.OpCode == OpCodes.Ldfld);
        Assert.Equal(1, CountCalls(escape.Body.Instructions, "<Values>k__ListShim"));
        Assert.Equal(1, CountCalls(escape.Body.Instructions, "Consume"));

        // The constructor's field-initializer store was dropped: native storage is
        // authoritative and unattached during construction.
        var ctor = type.Methods.Single(m => m.IsConstructor && !m.IsStatic);
        Assert.DoesNotContain(ctor.Body.Instructions, i => i.OpCode == OpCodes.Stfld);

        // A dynamic list has no fixed blob slot, so its woven-table record is
        // name:0:0:20 (offset 0, size 0, dynamic-list tag 20).
        var attribute = Assert.Single(type.CustomAttributes, a =>
            a.AttributeType.FullName == "Acacia.Engine.CompilerServices.AcaciaWovenFieldsAttribute"
        );
        Assert.Equal("1:Values:0:0:241", (string)attribute.ConstructorArguments[2].Value);
    }

    [Fact]
    public void Tier4_weave_rewrites_string_list_field_through_string_helpers()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.None, stringElement: true);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(ListScriptFqn);

        Assert.DoesNotContain(type.Fields, f => f.Name == "Names");
        Assert.DoesNotContain(type.Properties, p => p.Name == "Names");

        // A string list is variable-width, so the set-all forwarder routes through the
        // string whole-list helper, never the fixed-width value helper.
        var setAll = Assert.Single(type.Methods, m => m.Name == "<Names>k__ListSetAll");
        Assert.Equal(1, CountCalls(setAll.Body.Instructions, "WriteWholeListStrings"));
        Assert.Equal(0, CountCalls(setAll.Body.Instructions, "WriteWholeListValue"));

        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(tick.Body.Instructions, i => i.OpCode == OpCodes.Ldfld);
        Assert.DoesNotContain(tick.Body.Instructions, CallTargetsList);

        var attribute = Assert.Single(type.CustomAttributes, a =>
            a.AttributeType.FullName == "Acacia.Engine.CompilerServices.AcaciaWovenFieldsAttribute"
        );
        Assert.Equal("1:Names:0:0:241", (string)attribute.ConstructorArguments[2].Value);
    }

    [Fact]
    public void Tier46_weave_rewrites_list_compound_indexers()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.None, stringElement: false, withCompoundIndexers: true);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(ListScriptFqn);
        var spilled = type.Methods.Single(m => m.Name == "CompoundSpill");
        Assert.Contains(spilled.Body.Variables, variable =>
            variable.VariableType.Resolve()?.FullName == "Acacia.Engine.CompilerServices.AcaciaScriptList`1"
        );

        foreach (string methodName in new[] { "CompoundSpill", "PrefixIncrement", "PostfixIncrement" })
        {
            var method = type.Methods.Single(m => m.Name == methodName);
            Assert.DoesNotContain(method.Body.Instructions, CallTargetsList);
            Assert.Equal(1, CountCalls(method.Body.Instructions, "<Values>k__ListShim"));
            Assert.Equal(1, CountCalls(method.Body.Instructions, "get_Item"));
            Assert.Equal(1, CountCalls(method.Body.Instructions, "set_Item"));
        }
    }
}
