using Mono.Cecil;
using Mono.Cecil.Cil;
using Xunit;
using static Acacia.Weaver.ShippedMetadata.ShippedMetadataCanonicalizer;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{
    [Fact]
    public void Tier4_woven_list_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        foreach (var stringElement in new[] { false, true })
        {
            var unwoven = BuildTier4ListFixtureAssembly(ListFixtureFlaw.None, stringElement);
            var woven = BuildTier4ListFixtureAssembly(ListFixtureFlaw.None, stringElement);
            Weaver.Run(new WeaveOptions(woven, ReferencePaths));

            // The redirected member calls, the retyped foreach enumerator (struct local,
            // constrained. dispose), the set-all forwarders, and the dropped ctor
            // initializer must be fully verifiable IL, on both element shapes.
            Assert.Empty(RunIlVerify(ilverify, unwoven));
            Assert.Empty(RunIlVerify(ilverify, woven));
        }
    }

    [Fact]
    public void Tier4_list_weave_is_idempotent()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.None, stringElement: false);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        // A second weave sees the marker and short-circuits: the field-weave pass does
        // not run again (no double rewrite of the already-woven live-view sites).
        var second = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.DoesNotContain("tier1-field-weave", second.AppliedPasses);
    }

    [Fact]
    public void Tier4_weave_errors_loudly_on_unsupported_list_member()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.UnsupportedMember, stringElement: false);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("Reverse", ex.Message);
        Assert.Contains("no live-view equivalent", ex.Message);
        Assert.Contains(ListScriptFqn + ".Values", ex.Message);

        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier4_weave_errors_loudly_on_concrete_list_sink()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.ConcreteSink, stringElement: false);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("stored into a concrete List<T> slot", ex.Message);
        Assert.Contains(ListScriptFqn + ".Values", ex.Message);

        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier4_weave_errors_loudly_on_ldflda_of_list_field()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.Ldflda, stringElement: false);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("ldflda", ex.Message);
        Assert.Contains(ListScriptFqn + ".Values", ex.Message);

        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier4_weave_errors_loudly_on_list_object_escape()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.ObjectEscape, stringElement: false);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("System.Object::ReferenceEquals", ex.Message);
        Assert.Contains(ListScriptFqn + ".Values", ex.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier4_weave_errors_loudly_on_mixed_list_enumerator_producers()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.MixedEnumeratorProducer, stringElement: false);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("mixed or non-woven collection producers", ex.Message);
        Assert.Contains(ListScriptFqn + ".Values", ex.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier46_list_compound_indexer_unsafe_locals_are_rejected()
    {
        foreach (
            ListFixtureFlaw flaw in new[] { ListFixtureFlaw.MixedCompoundLocal, ListFixtureFlaw.CompoundLocalAddress }
        )
        {
            var dll = BuildTier4ListFixtureAssembly(flaw, stringElement: false);
            var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
            Assert.Contains("stored into a concrete List<T> slot", ex.Message);
            Assert.Contains(ListScriptFqn + ".Values", ex.Message);
            Assert.Null(Weaver.Inspect(dll));
        }
    }

    [Fact]
    public void Tier4_list_manifest_rejects_undefined_element_tag()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.None, stringElement: false, manifestElementTag: 23);
        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("unsupported element tag 23", ex.Message);
    }

    [Fact]
    public void Tier4_list_manifest_rejects_element_type_skew()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.None, stringElement: false, manifestElementTag: 13);
        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("compiled element type 'System.Int32'", ex.Message);
        Assert.Contains("maps to tag 1", ex.Message);
    }

    /// Synthesize a post-generator game assembly whose one script carries a single
    /// <c>List&lt;T&gt;</c> field (a <c>List&lt;int&gt;</c> with tag-1 value elements, or
    /// a <c>List&lt;string&gt;</c> with tag-13 string elements), a constructor
    /// initializer, a spread of member sites (Add/Count/indexer/Contains/Clear/ToArray),
    /// a <c>foreach</c>, an <c>IEnumerable&lt;T&gt;</c> hand-off, and whole-list/null
    /// reassignments, plus the baked manifest naming it under <c>dynamicFields</c> as a
    /// dynamic list (kind 2). A non-<see cref="ListFixtureFlaw.None"/> flaw adds one
    /// unweavable site (an unsupported member, a concrete-<c>List&lt;T&gt;</c> sink, or
    /// an <c>ldflda</c>) the weave must reject loudly.
    private static string BuildTier4ListFixtureAssembly(
        ListFixtureFlaw flaw,
        bool stringElement,
        byte? manifestElementTag = null,
        bool withCompoundIndexers = false
    )
    {
        var dir = ScratchDirectory.Create("acacia-weaver-tier4-list-");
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

        var script = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedListScript",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase
        );
        module.Types.Add(script);

        byte elementTag = stringElement ? (byte)13 : (byte)1;
        string fieldName = stringElement ? "Names" : "Values";

        // Import the concrete BCL List<T> surface via reflection so the fixture carries
        // real member signatures (the shape Roslyn emits), not hand-built refs.
        Type listClrType = stringElement ? typeof(List<string>) : typeof(List<int>);
        Type enumClrType = stringElement ? typeof(List<string>.Enumerator) : typeof(List<int>.Enumerator);
        Type enumerableClrType = stringElement ? typeof(IEnumerable<string>) : typeof(IEnumerable<int>);

        var listType = module.ImportReference(listClrType);
        var listCtor = module.ImportReference(listClrType.GetConstructor(Type.EmptyTypes));
        var addM = module.ImportReference(listClrType.GetMethod("Add"));
        var getCount = module.ImportReference(listClrType.GetMethod("get_Count"));
        var getItem = module.ImportReference(listClrType.GetMethod("get_Item"));
        var setItem = module.ImportReference(listClrType.GetMethod("set_Item"));
        var containsM = module.ImportReference(listClrType.GetMethod("Contains"));
        var clearM = module.ImportReference(listClrType.GetMethod("Clear"));
        var toArrayM = module.ImportReference(listClrType.GetMethod("ToArray"));
        var getEnumerator = module.ImportReference(listClrType.GetMethod("GetEnumerator", Type.EmptyTypes));
        var enumTypeRef = module.ImportReference(enumClrType);
        var enumGetCurrent = module.ImportReference(enumClrType.GetMethod("get_Current"));
        var enumMoveNext = module.ImportReference(enumClrType.GetMethod("MoveNext"));
        var disposeM = module.ImportReference(typeof(IDisposable).GetMethod("Dispose"));
        var enumerableTypeRef = module.ImportReference(enumerableClrType);

        var field = new FieldDefinition(fieldName, FieldAttributes.Public, listType);
        script.Fields.Add(field);

        void EmitValue(ILProcessor il)
        {
            if (stringElement)
            {
                il.Emit(OpCodes.Ldstr, "x");
            }
            else
            {
                il.Emit(OpCodes.Ldc_I4_7);
            }
        }

        // Constructor with a `Field = new List<T>();` initializer in the store-before-
        // base-call order the C# compiler emits.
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
        ctorIl.Emit(OpCodes.Newobj, listCtor);
        ctorIl.Emit(OpCodes.Stfld, field);
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        ctorIl.Emit(OpCodes.Ret);
        script.Methods.Add(ctor);

        // Add, Count, indexer get, indexer set, Contains, Clear, ToArray.
        var tick = new MethodDefinition("Tick", MethodAttributes.Public, module.TypeSystem.Void);
        var t = tick.Body.GetILProcessor();
        t.Emit(OpCodes.Ldarg_0);
        t.Emit(OpCodes.Ldfld, field);
        EmitValue(t);
        t.Emit(OpCodes.Callvirt, addM);
        t.Emit(OpCodes.Ldarg_0);
        t.Emit(OpCodes.Ldfld, field);
        t.Emit(OpCodes.Callvirt, getCount);
        t.Emit(OpCodes.Pop);
        t.Emit(OpCodes.Ldarg_0);
        t.Emit(OpCodes.Ldfld, field);
        t.Emit(OpCodes.Ldc_I4_0);
        t.Emit(OpCodes.Callvirt, getItem);
        t.Emit(OpCodes.Pop);
        t.Emit(OpCodes.Ldarg_0);
        t.Emit(OpCodes.Ldfld, field);
        t.Emit(OpCodes.Ldc_I4_1);
        EmitValue(t);
        t.Emit(OpCodes.Callvirt, setItem);
        t.Emit(OpCodes.Ldarg_0);
        t.Emit(OpCodes.Ldfld, field);
        EmitValue(t);
        t.Emit(OpCodes.Callvirt, containsM);
        t.Emit(OpCodes.Pop);
        t.Emit(OpCodes.Ldarg_0);
        t.Emit(OpCodes.Ldfld, field);
        t.Emit(OpCodes.Callvirt, clearM);
        t.Emit(OpCodes.Ldarg_0);
        t.Emit(OpCodes.Ldfld, field);
        t.Emit(OpCodes.Callvirt, toArrayM);
        t.Emit(OpCodes.Pop);
        t.Emit(OpCodes.Ret);
        script.Methods.Add(tick);

        if (withCompoundIndexers)
        {
            if (stringElement)
            {
                throw new InvalidOperationException("Compound list fixture requires List<int>.");
            }

            var getCompoundIndex = new MethodDefinition(
                "GetCompoundIndex",
                MethodAttributes.Private | MethodAttributes.Static,
                module.TypeSystem.Int32
            );
            var indexIl = getCompoundIndex.Body.GetILProcessor();
            indexIl.Emit(OpCodes.Ldc_I4_0);
            indexIl.Emit(OpCodes.Ret);
            script.Methods.Add(getCompoundIndex);

            var spill = new MethodDefinition("CompoundSpill", MethodAttributes.Public, module.TypeSystem.Void);
            spill.Body.InitLocals = true;
            var spillReceiver = new VariableDefinition(listType);
            var spillIndex = new VariableDefinition(module.TypeSystem.Int32);
            spill.Body.Variables.Add(spillReceiver);
            spill.Body.Variables.Add(spillIndex);
            var spi = spill.Body.GetILProcessor();
            spi.Emit(OpCodes.Ldarg_0);
            spi.Emit(OpCodes.Ldfld, field);
            spi.Emit(OpCodes.Stloc_0);
            spi.Emit(OpCodes.Call, getCompoundIndex);
            spi.Emit(OpCodes.Stloc_1);
            spi.Emit(OpCodes.Ldloc_0);
            spi.Emit(OpCodes.Ldloc_1);
            spi.Emit(OpCodes.Ldloc_0);
            spi.Emit(OpCodes.Ldloc_1);
            spi.Emit(OpCodes.Callvirt, getItem);
            spi.Emit(OpCodes.Ldc_I4_1);
            spi.Emit(OpCodes.Add);
            spi.Emit(OpCodes.Callvirt, setItem);
            spi.Emit(OpCodes.Ret);
            script.Methods.Add(spill);

            MethodDefinition BuildIncrement(string name, bool postfix)
            {
                var increment = new MethodDefinition(name, MethodAttributes.Public, module.TypeSystem.Int32);
                increment.Body.InitLocals = true;
                var index = new VariableDefinition(module.TypeSystem.Int32);
                var value = new VariableDefinition(module.TypeSystem.Int32);
                increment.Body.Variables.Add(index);
                increment.Body.Variables.Add(value);
                var ii = increment.Body.GetILProcessor();
                ii.Emit(OpCodes.Ldarg_0);
                ii.Emit(OpCodes.Ldfld, field);
                ii.Emit(OpCodes.Call, getCompoundIndex);
                ii.Emit(OpCodes.Stloc_0);
                ii.Emit(OpCodes.Dup);
                ii.Emit(OpCodes.Ldloc_0);
                ii.Emit(OpCodes.Callvirt, getItem);
                if (postfix)
                {
                    ii.Emit(OpCodes.Stloc_1);
                    ii.Emit(OpCodes.Ldloc_0);
                    ii.Emit(OpCodes.Ldloc_1);
                    ii.Emit(OpCodes.Ldc_I4_1);
                    ii.Emit(OpCodes.Add);
                }
                else
                {
                    ii.Emit(OpCodes.Ldc_I4_1);
                    ii.Emit(OpCodes.Add);
                    ii.Emit(OpCodes.Stloc_1);
                    ii.Emit(OpCodes.Ldloc_0);
                    ii.Emit(OpCodes.Ldloc_1);
                }
                ii.Emit(OpCodes.Callvirt, setItem);
                ii.Emit(OpCodes.Ldloc_1);
                ii.Emit(OpCodes.Ret);
                script.Methods.Add(increment);
                return increment;
            }

            BuildIncrement("PrefixIncrement", postfix: false);
            BuildIncrement("PostfixIncrement", postfix: true);
        }

        // Whole-list reassignment in a non-constructor: `Field = new List<T>();`.
        var replace = new MethodDefinition("Replace", MethodAttributes.Public, module.TypeSystem.Void);
        var r = replace.Body.GetILProcessor();
        r.Emit(OpCodes.Ldarg_0);
        r.Emit(OpCodes.Newobj, listCtor);
        r.Emit(OpCodes.Stfld, field);
        r.Emit(OpCodes.Ret);
        script.Methods.Add(replace);

        // Null assignment: `Field = null;`.
        var setNull = new MethodDefinition("SetNull", MethodAttributes.Public, module.TypeSystem.Void);
        var s = setNull.Body.GetILProcessor();
        s.Emit(OpCodes.Ldarg_0);
        s.Emit(OpCodes.Ldnull);
        s.Emit(OpCodes.Stfld, field);
        s.Emit(OpCodes.Ret);
        script.Methods.Add(setNull);

        // A static sink taking IEnumerable<T> (the LINQ/interface hand-off shape).
        var consume = new MethodDefinition(
            "Consume",
            MethodAttributes.Private | MethodAttributes.Static | MethodAttributes.HideBySig,
            module.TypeSystem.Void
        );
        consume.Parameters.Add(new ParameterDefinition("items", ParameterAttributes.None, enumerableTypeRef));
        consume.Body.GetILProcessor().Emit(OpCodes.Ret);
        script.Methods.Add(consume);

        var escape = new MethodDefinition("Escape", MethodAttributes.Public, module.TypeSystem.Void);
        var e = escape.Body.GetILProcessor();
        e.Emit(OpCodes.Ldarg_0);
        e.Emit(OpCodes.Ldfld, field);
        e.Emit(OpCodes.Call, consume);
        e.Emit(OpCodes.Ret);
        script.Methods.Add(escape);

        // foreach (var x in Field) { } exactly as Roslyn lowers it: struct enumerator
        // in a local, MoveNext/Current via ldloca, try/finally with a constrained.
        // IDisposable.Dispose.
        var loop = new MethodDefinition("Loop", MethodAttributes.Public, module.TypeSystem.Void);
        loop.Body.InitLocals = true;
        var enumLocal = new VariableDefinition(enumTypeRef);
        loop.Body.Variables.Add(enumLocal);
        var l = loop.Body.GetILProcessor();

        var bodyStart = Instruction.Create(OpCodes.Ldloca_S, enumLocal);
        var current = Instruction.Create(OpCodes.Call, enumGetCurrent);
        var popCurrent = Instruction.Create(OpCodes.Pop);
        var checkStart = Instruction.Create(OpCodes.Ldloca_S, enumLocal);
        var moveNext = Instruction.Create(OpCodes.Call, enumMoveNext);
        var afterRet = Instruction.Create(OpCodes.Ret);
        var brToCheck = Instruction.Create(OpCodes.Br_S, checkStart);
        var brtrueBody = Instruction.Create(OpCodes.Brtrue_S, bodyStart);
        var leaveAfter = Instruction.Create(OpCodes.Leave_S, afterRet);
        var finStart = Instruction.Create(OpCodes.Ldloca_S, enumLocal);
        var constrained = Instruction.Create(OpCodes.Constrained, enumTypeRef);
        var dispose = Instruction.Create(OpCodes.Callvirt, disposeM);
        var endFinally = Instruction.Create(OpCodes.Endfinally);

        l.Emit(OpCodes.Ldarg_0);
        l.Emit(OpCodes.Ldfld, field);
        l.Emit(OpCodes.Callvirt, getEnumerator);
        l.Emit(OpCodes.Stloc, enumLocal);
        l.Append(brToCheck);
        l.Append(bodyStart);
        l.Append(current);
        l.Append(popCurrent);
        l.Append(checkStart);
        l.Append(moveNext);
        l.Append(brtrueBody);
        l.Append(leaveAfter);
        l.Append(finStart);
        l.Append(constrained);
        l.Append(dispose);
        l.Append(endFinally);
        l.Append(afterRet);
        loop.Body.ExceptionHandlers.Add(
            new ExceptionHandler(ExceptionHandlerType.Finally)
            {
                TryStart = brToCheck,
                TryEnd = finStart,
                HandlerStart = finStart,
                HandlerEnd = afterRet,
            }
        );
        script.Methods.Add(loop);

        switch (flaw)
        {
            case ListFixtureFlaw.UnsupportedMember:
            {
                // `Field.Reverse();` — an in-place List<T> member the live view has no
                // equivalent for.
                var reverse = module.ImportReference(listClrType.GetMethod("Reverse", Type.EmptyTypes));
                var bad = new MethodDefinition("Bad", MethodAttributes.Public, module.TypeSystem.Void);
                var b = bad.Body.GetILProcessor();
                b.Emit(OpCodes.Ldarg_0);
                b.Emit(OpCodes.Ldfld, field);
                b.Emit(OpCodes.Callvirt, reverse);
                b.Emit(OpCodes.Ret);
                script.Methods.Add(bad);
                break;
            }

            case ListFixtureFlaw.ConcreteSink:
            {
                // `List<T> leaked = this.Field;` — a hand-off to a concrete List<T> slot.
                var bad = new MethodDefinition("Bad", MethodAttributes.Public, module.TypeSystem.Void);
                bad.Body.InitLocals = true;
                bad.Body.Variables.Add(new VariableDefinition(listType));
                var b = bad.Body.GetILProcessor();
                b.Emit(OpCodes.Ldarg_0);
                b.Emit(OpCodes.Ldfld, field);
                b.Emit(OpCodes.Stloc_0);
                b.Emit(OpCodes.Ret);
                script.Methods.Add(bad);
                break;
            }

            case ListFixtureFlaw.Ldflda:
            {
                // The list field taken by managed address.
                var bad = new MethodDefinition("Bad", MethodAttributes.Public, module.TypeSystem.Void);
                var b = bad.Body.GetILProcessor();
                b.Emit(OpCodes.Ldarg_0);
                b.Emit(OpCodes.Ldflda, field);
                b.Emit(OpCodes.Pop);
                b.Emit(OpCodes.Ret);
                script.Methods.Add(bad);
                break;
            }

            case ListFixtureFlaw.ObjectEscape:
            {
                var bad = new MethodDefinition("Bad", MethodAttributes.Public, module.TypeSystem.Void);
                var b = bad.Body.GetILProcessor();
                b.Emit(OpCodes.Ldarg_0);
                b.Emit(OpCodes.Ldfld, field);
                b.Emit(OpCodes.Ldnull);
                b.Emit(
                    OpCodes.Call,
                    module.ImportReference(
                        typeof(object).GetMethod("ReferenceEquals", new[] { typeof(object), typeof(object) })!
                    )
                );
                b.Emit(OpCodes.Pop);
                b.Emit(OpCodes.Ret);
                script.Methods.Add(bad);
                break;
            }

            case ListFixtureFlaw.MixedEnumeratorProducer:
            {
                var bad = new MethodDefinition("Bad", MethodAttributes.Public, module.TypeSystem.Void);
                bad.Parameters.Add(new ParameterDefinition("other", ParameterAttributes.None, listType));
                bad.Body.InitLocals = true;
                var mixed = new VariableDefinition(enumTypeRef);
                bad.Body.Variables.Add(mixed);
                var b = bad.Body.GetILProcessor();
                b.Emit(OpCodes.Ldarg_0);
                b.Emit(OpCodes.Ldfld, field);
                b.Emit(OpCodes.Callvirt, getEnumerator);
                b.Emit(OpCodes.Stloc, mixed);
                b.Emit(OpCodes.Ldarg_1);
                b.Emit(OpCodes.Callvirt, getEnumerator);
                b.Emit(OpCodes.Stloc, mixed);
                b.Emit(OpCodes.Ldloca, mixed);
                b.Emit(OpCodes.Call, enumMoveNext);
                b.Emit(OpCodes.Pop);
                b.Emit(OpCodes.Ret);
                script.Methods.Add(bad);
                break;
            }

            case ListFixtureFlaw.MixedCompoundLocal:
            {
                var bad = new MethodDefinition("Bad", MethodAttributes.Public, module.TypeSystem.Void);
                bad.Parameters.Add(new ParameterDefinition("other", ParameterAttributes.None, listType));
                bad.Body.InitLocals = true;
                var receiver = new VariableDefinition(listType);
                bad.Body.Variables.Add(receiver);
                var b = bad.Body.GetILProcessor();
                b.Emit(OpCodes.Ldarg_0);
                b.Emit(OpCodes.Ldfld, field);
                b.Emit(OpCodes.Stloc, receiver);
                b.Emit(OpCodes.Ldarg_1);
                b.Emit(OpCodes.Stloc, receiver);
                b.Emit(OpCodes.Ldloc, receiver);
                b.Emit(OpCodes.Ldc_I4_0);
                b.Emit(OpCodes.Ldloc, receiver);
                b.Emit(OpCodes.Ldc_I4_0);
                b.Emit(OpCodes.Callvirt, getItem);
                b.Emit(OpCodes.Ldc_I4_1);
                b.Emit(OpCodes.Add);
                b.Emit(OpCodes.Callvirt, setItem);
                b.Emit(OpCodes.Ret);
                script.Methods.Add(bad);
                break;
            }

            case ListFixtureFlaw.CompoundLocalAddress:
            {
                var bad = new MethodDefinition("Bad", MethodAttributes.Public, module.TypeSystem.Void);
                bad.Body.InitLocals = true;
                var receiver = new VariableDefinition(listType);
                bad.Body.Variables.Add(receiver);
                var b = bad.Body.GetILProcessor();
                b.Emit(OpCodes.Ldarg_0);
                b.Emit(OpCodes.Ldfld, field);
                b.Emit(OpCodes.Stloc, receiver);
                b.Emit(OpCodes.Ldloca, receiver);
                b.Emit(OpCodes.Pop);
                b.Emit(OpCodes.Ldloc, receiver);
                b.Emit(OpCodes.Ldc_I4_0);
                b.Emit(OpCodes.Ldloc, receiver);
                b.Emit(OpCodes.Ldc_I4_0);
                b.Emit(OpCodes.Callvirt, getItem);
                b.Emit(OpCodes.Ldc_I4_1);
                b.Emit(OpCodes.Add);
                b.Emit(OpCodes.Callvirt, setItem);
                b.Emit(OpCodes.Ret);
                script.Methods.Add(bad);
                break;
            }
        }

        // The baked manifest exactly as the source generator emits it: a list is a
        // dynamic list (kind 2) carrying its element tag under dynamicFields, with no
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
                + ListScriptFqn
                + "\",\"typeId\":1,\"fixedFields\":[],"
                + "\"dynamicFields\":[{\"name\":\""
                + fieldName
                + "\",\"memberPath\":[\""
                + fieldName
                + "\"],\"kind\":2,\"elementTag\":"
                + (manifestElementTag ?? elementTag)
                + ",\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],"
                + "\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}],\"aggregateFields\":[]}]}",
        };
        manifest.Fields.Add(json);

        WriteFixtureAssembly(assembly, dll);

        File.Copy(Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"), Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    // ------------------------------------------------------------------
    // Tier 4 — reference-element collections. An array or List<T> whose element
    // is an AssetRef<T> (tag 17), a Node, or a Component (tag 18) is stored as a
    // 16-byte GUID element and weaves through the reference helpers/factories,
    // exactly like a fixed reference field resolves per access.
    // ------------------------------------------------------------------

    private const string RefArrayScriptFqn = "Acacia.Weaver.TestFixtures.SynthesizedRefArrayScript";
    private const string RefListScriptFqn = "Acacia.Weaver.TestFixtures.SynthesizedRefListScript";
}
