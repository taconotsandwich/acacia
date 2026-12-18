using System.Runtime.InteropServices;
using Mono.Cecil;
using Mono.Cecil.Cil;
using static Acacia.Weaver.ShippedMetadata.ShippedMetadataCanonicalizer;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{
    private static string BuildTier45CollectionFixtureAssembly(
        byte dictionaryKeyTag = 1,
        bool omitDictionaryKeyTag = false,
        bool omitSetElementTag = false,
        byte dictionaryValueTag = 13,
        byte setElementTag = 1,
        CollectionFixtureFlaw flaw = CollectionFixtureFlaw.None,
        bool withCompoundIndexers = false
    )
    {
        var dir = ScratchDirectory.Create("acacia-weaver-tier45-collections-");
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
            scriptBaseDefinition.Methods.Single(m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0)
        );
        var script = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedCollectionScript",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            module.ImportReference(scriptBaseDefinition)
        );
        module.Types.Add(script);

        Type dictClr = typeof(Dictionary<int, string>);
        Type dictEnumClr = typeof(Dictionary<int, string>.Enumerator);
        Type keysClr = typeof(Dictionary<int, string>.KeyCollection);
        Type keyEnumClr = typeof(Dictionary<int, string>.KeyCollection.Enumerator);
        Type valuesClr = typeof(Dictionary<int, string>.ValueCollection);
        Type valueEnumClr = typeof(Dictionary<int, string>.ValueCollection.Enumerator);
        Type setClr = typeof(HashSet<int>);
        Type setEnumClr = typeof(HashSet<int>.Enumerator);
        Type namesClr = typeof(Dictionary<string, int>);
        var dictDefaultCtor = module.ImportReference(dictClr.GetConstructor(Type.EmptyTypes)!);
        var setDefaultCtor = module.ImportReference(setClr.GetConstructor(Type.EmptyTypes)!);
        var dictComparerCtor = module.ImportReference(
            dictClr.GetConstructor(new[] { typeof(IEqualityComparer<int>) })!
        );
        var namesComparerCtor = module.ImportReference(
            namesClr.GetConstructor(new[] { typeof(IEqualityComparer<string>) })!
        );

        GenericInstanceType Close(TypeReference open, params TypeReference[] arguments)
        {
            var closed = new GenericInstanceType(module.ImportReference(open));
            foreach (TypeReference argument in arguments)
            {
                closed.GenericArguments.Add(module.ImportReference(argument));
            }
            return closed;
        }

        var dictionaryOpen = module.ImportReference(typeof(Dictionary<,>));
        var hashSetOpen = module.ImportReference(typeof(HashSet<>));
        var dictionaryOpenDefinition = dictionaryOpen.Resolve();
        var hashSetOpenDefinition = hashSetOpen.Resolve();
        var dictionaryOpenCtor = module.ImportReference(
            dictionaryOpenDefinition.Methods.Single(method => method.IsConstructor && method.Parameters.Count == 0)
        );
        var hashSetOpenCtor = module.ImportReference(
            hashSetOpenDefinition.Methods.Single(method => method.IsConstructor && method.Parameters.Count == 0)
        );
        TypeReference intType = module.TypeSystem.Int32;
        TypeReference nodeType = module.ImportReference(engine.MainModule.GetType("Acacia.Engine.Node"));
        TypeReference cameraType = module.ImportReference(
            engine.MainModule.GetType("Acacia.Engine.Rendering3D.Camera3D")
        );
        TypeReference nodeAssetType = module.ImportReference(engine.MainModule.GetType("Acacia.Engine.NodeAsset"));
        TypeReference assetRefType = Close(engine.MainModule.GetType("Acacia.Engine.AssetRef`1"), nodeAssetType);

        GenericInstanceType assetDictionaryType = Close(dictionaryOpen, intType, assetRefType);
        GenericInstanceType nodeDictionaryType = Close(dictionaryOpen, intType, nodeType);
        GenericInstanceType cameraDictionaryType = Close(dictionaryOpen, intType, cameraType);
        GenericInstanceType assetSetType = Close(hashSetOpen, assetRefType);
        GenericInstanceType nodeSetType = Close(hashSetOpen, nodeType);
        GenericInstanceType cameraSetType = Close(hashSetOpen, cameraType);

        TypeReference dictType = module.ImportReference(dictClr);
        TypeReference setType = module.ImportReference(setClr);
        TypeReference namesType = module.ImportReference(namesClr);
        var lookup = new FieldDefinition("Lookup", FieldAttributes.Public, dictType);
        var names = new FieldDefinition("Names", FieldAttributes.Public, namesType);
        var seen = new FieldDefinition("Seen", FieldAttributes.Public, setType);
        var assetLookup = new FieldDefinition("AssetLookup", FieldAttributes.Public, assetDictionaryType);
        var nodeLookup = new FieldDefinition("NodeLookup", FieldAttributes.Public, nodeDictionaryType);
        var cameraLookup = new FieldDefinition("CameraLookup", FieldAttributes.Public, cameraDictionaryType);
        var assetSet = new FieldDefinition("AssetSet", FieldAttributes.Public, assetSetType);
        var nodeSet = new FieldDefinition("NodeSet", FieldAttributes.Public, nodeSetType);
        var cameraSet = new FieldDefinition("CameraSet", FieldAttributes.Public, cameraSetType);
        script.Fields.Add(lookup);
        script.Fields.Add(names);
        script.Fields.Add(seen);
        script.Fields.Add(assetLookup);
        script.Fields.Add(nodeLookup);
        script.Fields.Add(cameraLookup);
        script.Fields.Add(assetSet);
        script.Fields.Add(nodeSet);
        script.Fields.Add(cameraSet);

        MethodReference Method(Type owner, string methodName, params Type[] parameters) =>
            module.ImportReference(owner.GetMethod(methodName, parameters)!);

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
        ci.Emit(OpCodes.Call, module.ImportReference(typeof(EqualityComparer<int>).GetProperty("Default")!.GetMethod!));
        ci.Emit(OpCodes.Newobj, dictComparerCtor);
        ci.Emit(OpCodes.Stfld, lookup);
        ci.Emit(OpCodes.Ldarg_0);
        ci.Emit(OpCodes.Call, module.ImportReference(typeof(StringComparer).GetProperty("Ordinal")!.GetMethod!));
        ci.Emit(OpCodes.Newobj, namesComparerCtor);
        ci.Emit(OpCodes.Stfld, names);
        ci.Emit(OpCodes.Ldarg_0);
        ci.Emit(OpCodes.Newobj, setDefaultCtor);
        ci.Emit(OpCodes.Stfld, seen);
        foreach (
            (FieldDefinition field, GenericInstanceType fieldType, MethodReference openCtor) in new[]
            {
                (assetLookup, assetDictionaryType, dictionaryOpenCtor),
                (nodeLookup, nodeDictionaryType, dictionaryOpenCtor),
                (cameraLookup, cameraDictionaryType, dictionaryOpenCtor),
                (assetSet, assetSetType, hashSetOpenCtor),
                (nodeSet, nodeSetType, hashSetOpenCtor),
                (cameraSet, cameraSetType, hashSetOpenCtor),
            }
        )
        {
            ci.Emit(OpCodes.Ldarg_0);
            ci.Emit(OpCodes.Newobj, MakeHostInstanceGeneric(openCtor, fieldType));
            ci.Emit(OpCodes.Stfld, field);
        }
        ci.Emit(OpCodes.Ldarg_0);
        ci.Emit(OpCodes.Call, scriptBaseCtor);
        ci.Emit(OpCodes.Ret);
        script.Methods.Add(ctor);

        var exercise = new MethodDefinition("Exercise", MethodAttributes.Public, module.TypeSystem.Void);
        exercise.Body.InitLocals = true;
        var dictEnumerator = new VariableDefinition(module.ImportReference(dictEnumClr));
        var keyEnumerator = new VariableDefinition(module.ImportReference(keyEnumClr));
        var valueEnumerator = new VariableDefinition(module.ImportReference(valueEnumClr));
        var setEnumerator = new VariableDefinition(module.ImportReference(setEnumClr));
        var removed = new VariableDefinition(module.TypeSystem.String);
        var keyCollection = new VariableDefinition(module.ImportReference(keysClr));
        exercise.Body.Variables.Add(dictEnumerator);
        exercise.Body.Variables.Add(keyEnumerator);
        exercise.Body.Variables.Add(valueEnumerator);
        exercise.Body.Variables.Add(setEnumerator);
        exercise.Body.Variables.Add(removed);
        exercise.Body.Variables.Add(keyCollection);
        ILProcessor il = exercise.Body.GetILProcessor();

        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldfld, lookup);
        il.Emit(OpCodes.Ldc_I4_1);
        il.Emit(OpCodes.Ldstr, "one");
        il.Emit(OpCodes.Callvirt, Method(dictClr, "set_Item", typeof(int), typeof(string)));
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldfld, lookup);
        il.Emit(OpCodes.Ldc_I4_2);
        il.Emit(OpCodes.Ldstr, "two");
        il.Emit(OpCodes.Callvirt, Method(dictClr, "TryAdd", typeof(int), typeof(string)));
        il.Emit(OpCodes.Pop);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldfld, lookup);
        il.Emit(OpCodes.Ldc_I4_3);
        il.Emit(OpCodes.Ldloca, removed);
        il.Emit(OpCodes.Callvirt, Method(dictClr, "Remove", typeof(int), typeof(string).MakeByRefType()));
        il.Emit(OpCodes.Pop);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldfld, lookup);
        il.Emit(OpCodes.Callvirt, Method(dictClr, "get_Count"));
        il.Emit(OpCodes.Pop);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldfld, lookup);
        il.Emit(OpCodes.Callvirt, Method(dictClr, "get_Comparer"));
        il.Emit(OpCodes.Pop);

        void EmitEnumeratorProbe(
            FieldDefinition field,
            MethodReference? projection,
            Type collectionType,
            Type enumType,
            VariableDefinition local
        )
        {
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldfld, field);
            if (projection is not null)
            {
                il.Emit(OpCodes.Callvirt, projection);
            }
            il.Emit(OpCodes.Callvirt, Method(collectionType, "GetEnumerator"));
            il.Emit(OpCodes.Stloc, local);
            il.Emit(OpCodes.Ldloca, local);
            il.Emit(OpCodes.Call, Method(enumType, "get_Current"));
            il.Emit(OpCodes.Pop);
            il.Emit(OpCodes.Ldloca, local);
            il.Emit(OpCodes.Call, Method(enumType, "MoveNext"));
            il.Emit(OpCodes.Pop);
        }

        EmitEnumeratorProbe(lookup, null, dictClr, dictEnumClr, dictEnumerator);
        EmitEnumeratorProbe(lookup, Method(dictClr, "get_Keys"), keysClr, keyEnumClr, keyEnumerator);
        EmitEnumeratorProbe(lookup, Method(dictClr, "get_Values"), valuesClr, valueEnumClr, valueEnumerator);

        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldfld, lookup);
        il.Emit(OpCodes.Callvirt, Method(dictClr, "get_Keys"));
        il.Emit(OpCodes.Callvirt, Method(keysClr, "get_Count"));
        il.Emit(OpCodes.Pop);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldfld, lookup);
        il.Emit(OpCodes.Callvirt, Method(dictClr, "get_Values"));
        il.Emit(OpCodes.Callvirt, Method(valuesClr, "get_Count"));
        il.Emit(OpCodes.Pop);

        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldfld, lookup);
        il.Emit(OpCodes.Callvirt, Method(dictClr, "get_Keys"));
        il.Emit(OpCodes.Stloc, keyCollection);
        il.Emit(OpCodes.Ldloc, keyCollection);
        il.Emit(OpCodes.Callvirt, Method(keysClr, "get_Count"));
        il.Emit(OpCodes.Pop);

        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldfld, seen);
        il.Emit(OpCodes.Ldc_I4_1);
        il.Emit(OpCodes.Callvirt, Method(setClr, "Add", typeof(int)));
        il.Emit(OpCodes.Pop);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldfld, seen);
        il.Emit(OpCodes.Callvirt, Method(setClr, "get_Comparer"));
        il.Emit(OpCodes.Pop);
        EmitEnumeratorProbe(seen, null, setClr, setEnumClr, setEnumerator);
        il.Emit(OpCodes.Ret);
        script.Methods.Add(exercise);

        if (withCompoundIndexers)
        {
            var getCompoundKey = new MethodDefinition(
                "GetCompoundKey",
                MethodAttributes.Private | MethodAttributes.Static,
                module.TypeSystem.String
            );
            var keyIl = getCompoundKey.Body.GetILProcessor();
            keyIl.Emit(OpCodes.Ldstr, "key");
            keyIl.Emit(OpCodes.Ret);
            script.Methods.Add(getCompoundKey);

            MethodReference namesGetItem = Method(namesClr, "get_Item", typeof(string));
            MethodReference namesSetItem = Method(namesClr, "set_Item", typeof(string), typeof(int));
            var spill = new MethodDefinition(
                "DictionaryCompoundSpill",
                MethodAttributes.Public,
                module.TypeSystem.Void
            );
            spill.Body.InitLocals = true;
            var spillReceiver = new VariableDefinition(namesType);
            var spillKey = new VariableDefinition(module.TypeSystem.String);
            spill.Body.Variables.Add(spillReceiver);
            spill.Body.Variables.Add(spillKey);
            var spi = spill.Body.GetILProcessor();
            spi.Emit(OpCodes.Ldarg_0);
            spi.Emit(OpCodes.Ldfld, names);
            spi.Emit(OpCodes.Stloc_0);
            spi.Emit(OpCodes.Call, getCompoundKey);
            spi.Emit(OpCodes.Stloc_1);
            spi.Emit(OpCodes.Ldloc_0);
            spi.Emit(OpCodes.Ldloc_1);
            spi.Emit(OpCodes.Ldloc_0);
            spi.Emit(OpCodes.Ldloc_1);
            spi.Emit(OpCodes.Callvirt, namesGetItem);
            spi.Emit(OpCodes.Ldc_I4_1);
            spi.Emit(OpCodes.Add);
            spi.Emit(OpCodes.Callvirt, namesSetItem);
            spi.Emit(OpCodes.Ret);
            script.Methods.Add(spill);

            MethodDefinition BuildIncrement(string name, bool postfix)
            {
                var increment = new MethodDefinition(name, MethodAttributes.Public, module.TypeSystem.Int32);
                increment.Body.InitLocals = true;
                var key = new VariableDefinition(module.TypeSystem.String);
                var value = new VariableDefinition(module.TypeSystem.Int32);
                increment.Body.Variables.Add(key);
                increment.Body.Variables.Add(value);
                var ii = increment.Body.GetILProcessor();
                ii.Emit(OpCodes.Ldarg_0);
                ii.Emit(OpCodes.Ldfld, names);
                ii.Emit(OpCodes.Call, getCompoundKey);
                ii.Emit(OpCodes.Stloc_0);
                ii.Emit(OpCodes.Dup);
                ii.Emit(OpCodes.Ldloc_0);
                ii.Emit(OpCodes.Callvirt, namesGetItem);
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
                ii.Emit(OpCodes.Callvirt, namesSetItem);
                ii.Emit(OpCodes.Ldloc_1);
                ii.Emit(OpCodes.Ret);
                script.Methods.Add(increment);
                return increment;
            }

            BuildIncrement("DictionaryPrefixIncrement", postfix: false);
            BuildIncrement("DictionaryPostfixIncrement", postfix: true);
        }

        var replace = new MethodDefinition("Replace", MethodAttributes.Public, module.TypeSystem.Void);
        replace.Parameters.Add(new ParameterDefinition("lookup", ParameterAttributes.None, dictType));
        replace.Parameters.Add(new ParameterDefinition("seen", ParameterAttributes.None, setType));
        var ri = replace.Body.GetILProcessor();
        ri.Emit(OpCodes.Ldarg_0);
        ri.Emit(OpCodes.Ldarg_1);
        ri.Emit(OpCodes.Stfld, lookup);
        ri.Emit(OpCodes.Ldarg_0);
        ri.Emit(OpCodes.Ldarg_2);
        ri.Emit(OpCodes.Stfld, seen);
        ri.Emit(OpCodes.Ret);
        script.Methods.Add(replace);

        var nearby = new MethodDefinition("NearbyCustomComparer", MethodAttributes.Public, module.TypeSystem.Void);
        nearby.Parameters.Add(
            new ParameterDefinition(
                "comparer",
                ParameterAttributes.None,
                module.ImportReference(typeof(IEqualityComparer<int>))
            )
        );
        nearby.Body.InitLocals = true;
        var unrelated = new VariableDefinition(dictType);
        nearby.Body.Variables.Add(unrelated);
        var ni = nearby.Body.GetILProcessor();
        ni.Emit(OpCodes.Ldarg_1);
        ni.Emit(OpCodes.Newobj, dictComparerCtor);
        ni.Emit(OpCodes.Stloc, unrelated);
        ni.Emit(OpCodes.Ldarg_0);
        ni.Emit(OpCodes.Newobj, dictDefaultCtor);
        ni.Emit(OpCodes.Stfld, lookup);
        ni.Emit(OpCodes.Ret);
        script.Methods.Add(nearby);

        if (flaw != CollectionFixtureFlaw.None)
        {
            var bad = new MethodDefinition("Bad", MethodAttributes.Public, module.TypeSystem.Void);
            ILProcessor bi = bad.Body.GetILProcessor();
            switch (flaw)
            {
                case CollectionFixtureFlaw.DictionaryLdflda:
                    bi.Emit(OpCodes.Ldarg_0);
                    bi.Emit(OpCodes.Ldflda, lookup);
                    bi.Emit(OpCodes.Pop);
                    break;
                case CollectionFixtureFlaw.SetLdflda:
                    bi.Emit(OpCodes.Ldarg_0);
                    bi.Emit(OpCodes.Ldflda, seen);
                    bi.Emit(OpCodes.Pop);
                    break;
                case CollectionFixtureFlaw.ConcreteDictionarySink:
                    bad.Body.InitLocals = true;
                    bad.Body.Variables.Add(new VariableDefinition(dictType));
                    bi.Emit(OpCodes.Ldarg_0);
                    bi.Emit(OpCodes.Ldfld, lookup);
                    bi.Emit(OpCodes.Stloc_0);
                    break;
                case CollectionFixtureFlaw.ConcreteProjectionSink:
                    bad.ReturnType = module.ImportReference(keysClr);
                    bi.Emit(OpCodes.Ldarg_0);
                    bi.Emit(OpCodes.Ldfld, lookup);
                    bi.Emit(OpCodes.Callvirt, Method(dictClr, "get_Keys"));
                    bi.Emit(OpCodes.Ret);
                    script.Methods.Add(bad);
                    bad = null!;
                    break;
                case CollectionFixtureFlaw.CollectionsMarshal:
                {
                    bad.Body.InitLocals = true;
                    var added = new VariableDefinition(module.TypeSystem.Boolean);
                    bad.Body.Variables.Add(added);
                    var marshal = typeof(CollectionsMarshal)
                        .GetMethods()
                        .Single(method =>
                            method.Name == "GetValueRefOrAddDefault" && method.GetGenericArguments().Length == 2
                        )
                        .MakeGenericMethod(typeof(int), typeof(string));
                    bi.Emit(OpCodes.Ldarg_0);
                    bi.Emit(OpCodes.Ldfld, lookup);
                    bi.Emit(OpCodes.Ldc_I4_1);
                    bi.Emit(OpCodes.Ldloca, added);
                    bi.Emit(OpCodes.Call, module.ImportReference(marshal));
                    bi.Emit(OpCodes.Pop);
                    break;
                }
                case CollectionFixtureFlaw.CustomComparer:
                    bad.Parameters.Add(
                        new ParameterDefinition(
                            "comparer",
                            ParameterAttributes.None,
                            module.ImportReference(typeof(IEqualityComparer<int>))
                        )
                    );
                    bi.Emit(OpCodes.Ldarg_0);
                    bi.Emit(OpCodes.Ldarg_1);
                    bi.Emit(OpCodes.Newobj, dictComparerCtor);
                    bi.Emit(OpCodes.Stfld, lookup);
                    break;
                case CollectionFixtureFlaw.UnsupportedMember:
                    bi.Emit(OpCodes.Ldarg_0);
                    bi.Emit(OpCodes.Ldfld, lookup);
                    bi.Emit(OpCodes.Ldc_I4, 16);
                    bi.Emit(OpCodes.Callvirt, Method(dictClr, "EnsureCapacity", typeof(int)));
                    bi.Emit(OpCodes.Pop);
                    break;
                case CollectionFixtureFlaw.ObjectSink:
                    bad.Body.InitLocals = true;
                    bad.Body.Variables.Add(new VariableDefinition(module.TypeSystem.Object));
                    bi.Emit(OpCodes.Ldarg_0);
                    bi.Emit(OpCodes.Ldfld, lookup);
                    bi.Emit(OpCodes.Stloc_0);
                    break;
                case CollectionFixtureFlaw.ReferenceEqualsNull:
                    bi.Emit(OpCodes.Ldarg_0);
                    bi.Emit(OpCodes.Ldfld, lookup);
                    bi.Emit(OpCodes.Ldnull);
                    bi.Emit(
                        OpCodes.Call,
                        module.ImportReference(
                            typeof(object).GetMethod("ReferenceEquals", new[] { typeof(object), typeof(object) })!
                        )
                    );
                    bi.Emit(OpCodes.Pop);
                    break;
                case CollectionFixtureFlaw.GetType:
                    bi.Emit(OpCodes.Ldarg_0);
                    bi.Emit(OpCodes.Ldfld, lookup);
                    bi.Emit(OpCodes.Callvirt, module.ImportReference(typeof(object).GetMethod("GetType")!));
                    bi.Emit(OpCodes.Pop);
                    break;
                case CollectionFixtureFlaw.SetObjectSink:
                    bad.Body.InitLocals = true;
                    bad.Body.Variables.Add(new VariableDefinition(module.TypeSystem.Object));
                    bi.Emit(OpCodes.Ldarg_0);
                    bi.Emit(OpCodes.Ldfld, seen);
                    bi.Emit(OpCodes.Stloc_0);
                    break;
                case CollectionFixtureFlaw.MixedProjectionProducer:
                {
                    bad.Parameters.Add(
                        new ParameterDefinition("chooseWoven", ParameterAttributes.None, module.TypeSystem.Boolean)
                    );
                    bad.Parameters.Add(new ParameterDefinition("other", ParameterAttributes.None, dictType));
                    bad.Body.InitLocals = true;
                    var mixedKeys = new VariableDefinition(module.ImportReference(keysClr));
                    bad.Body.Variables.Add(mixedKeys);
                    var wovenPath = Instruction.Create(OpCodes.Ldarg_0);
                    var store = Instruction.Create(OpCodes.Stloc, mixedKeys);
                    bi.Emit(OpCodes.Ldarg_1);
                    bi.Emit(OpCodes.Brtrue_S, wovenPath);
                    bi.Emit(OpCodes.Ldarg_2);
                    bi.Emit(OpCodes.Callvirt, Method(dictClr, "get_Keys"));
                    bi.Emit(OpCodes.Br_S, store);
                    bi.Append(wovenPath);
                    bi.Emit(OpCodes.Ldfld, lookup);
                    bi.Emit(OpCodes.Callvirt, Method(dictClr, "get_Keys"));
                    bi.Append(store);
                    bi.Emit(OpCodes.Ldloc, mixedKeys);
                    bi.Emit(OpCodes.Callvirt, Method(keysClr, "get_Count"));
                    bi.Emit(OpCodes.Pop);
                    break;
                }
                case CollectionFixtureFlaw.MixedDictionaryEnumeratorProducer:
                {
                    bad.Parameters.Add(new ParameterDefinition("other", ParameterAttributes.None, dictType));
                    bad.Body.InitLocals = true;
                    var mixedEnumerator = new VariableDefinition(module.ImportReference(dictEnumClr));
                    bad.Body.Variables.Add(mixedEnumerator);
                    bi.Emit(OpCodes.Ldarg_0);
                    bi.Emit(OpCodes.Ldfld, lookup);
                    bi.Emit(OpCodes.Callvirt, Method(dictClr, "GetEnumerator"));
                    bi.Emit(OpCodes.Stloc, mixedEnumerator);
                    bi.Emit(OpCodes.Ldarg_1);
                    bi.Emit(OpCodes.Callvirt, Method(dictClr, "GetEnumerator"));
                    bi.Emit(OpCodes.Stloc, mixedEnumerator);
                    bi.Emit(OpCodes.Ldloca, mixedEnumerator);
                    bi.Emit(OpCodes.Call, Method(dictEnumClr, "MoveNext"));
                    bi.Emit(OpCodes.Pop);
                    break;
                }
                case CollectionFixtureFlaw.MixedSetEnumeratorProducer:
                {
                    bad.Parameters.Add(new ParameterDefinition("other", ParameterAttributes.None, setType));
                    bad.Body.InitLocals = true;
                    var mixedEnumerator = new VariableDefinition(module.ImportReference(setEnumClr));
                    bad.Body.Variables.Add(mixedEnumerator);
                    bi.Emit(OpCodes.Ldarg_0);
                    bi.Emit(OpCodes.Ldfld, seen);
                    bi.Emit(OpCodes.Callvirt, Method(setClr, "GetEnumerator"));
                    bi.Emit(OpCodes.Stloc, mixedEnumerator);
                    bi.Emit(OpCodes.Ldarg_1);
                    bi.Emit(OpCodes.Callvirt, Method(setClr, "GetEnumerator"));
                    bi.Emit(OpCodes.Stloc, mixedEnumerator);
                    bi.Emit(OpCodes.Ldloca, mixedEnumerator);
                    bi.Emit(OpCodes.Call, Method(setEnumClr, "MoveNext"));
                    bi.Emit(OpCodes.Pop);
                    break;
                }
                case CollectionFixtureFlaw.MixedCompoundDictionaryLocal:
                {
                    bad.Parameters.Add(new ParameterDefinition("other", ParameterAttributes.None, namesType));
                    bad.Body.InitLocals = true;
                    var receiver = new VariableDefinition(namesType);
                    bad.Body.Variables.Add(receiver);
                    bi.Emit(OpCodes.Ldarg_0);
                    bi.Emit(OpCodes.Ldfld, names);
                    bi.Emit(OpCodes.Stloc, receiver);
                    bi.Emit(OpCodes.Ldarg_1);
                    bi.Emit(OpCodes.Stloc, receiver);
                    bi.Emit(OpCodes.Ldloc, receiver);
                    bi.Emit(OpCodes.Ldstr, "key");
                    bi.Emit(OpCodes.Ldloc, receiver);
                    bi.Emit(OpCodes.Ldstr, "key");
                    bi.Emit(OpCodes.Callvirt, Method(namesClr, "get_Item", typeof(string)));
                    bi.Emit(OpCodes.Ldc_I4_1);
                    bi.Emit(OpCodes.Add);
                    bi.Emit(OpCodes.Callvirt, Method(namesClr, "set_Item", typeof(string), typeof(int)));
                    break;
                }
                case CollectionFixtureFlaw.CompoundDictionaryLocalAddress:
                {
                    bad.Body.InitLocals = true;
                    var receiver = new VariableDefinition(namesType);
                    bad.Body.Variables.Add(receiver);
                    bi.Emit(OpCodes.Ldarg_0);
                    bi.Emit(OpCodes.Ldfld, names);
                    bi.Emit(OpCodes.Stloc, receiver);
                    bi.Emit(OpCodes.Ldloca, receiver);
                    bi.Emit(OpCodes.Pop);
                    bi.Emit(OpCodes.Ldloc, receiver);
                    bi.Emit(OpCodes.Ldstr, "key");
                    bi.Emit(OpCodes.Ldloc, receiver);
                    bi.Emit(OpCodes.Ldstr, "key");
                    bi.Emit(OpCodes.Callvirt, Method(namesClr, "get_Item", typeof(string)));
                    bi.Emit(OpCodes.Ldc_I4_1);
                    bi.Emit(OpCodes.Add);
                    bi.Emit(OpCodes.Callvirt, Method(namesClr, "set_Item", typeof(string), typeof(int)));
                    break;
                }
            }
            if (bad is not null)
            {
                bi.Emit(OpCodes.Ret);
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
        string dictionaryKeyTagJson = omitDictionaryKeyTag ? string.Empty : "\"keyTag\":" + dictionaryKeyTag + ",";
        string setElementTagJson = omitSetElementTag ? string.Empty : "\"elementTag\":" + setElementTag + ",";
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
                    + CollectionScriptFqn
                    + "\",\"typeId\":1,\"fixedFields\":[],\"dynamicFields\":["
                    + "{\"name\":\"Lookup\",\"memberPath\":[\"Lookup\"],\"kind\":3,\"elementTag\":0,"
                    + dictionaryKeyTagJson
                    + "\"valueTag\":"
                    + dictionaryValueTag
                    + ",\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\""
                    + "valueLayout\":[]},"
                    + "{\"name\":\"Names\",\"memberPath\":[\"Names\"],\"kind\":3,\"elementTag\":0,\"keyTag\":13,"
                    + "\"valueTag\":1,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":"
                    + "[],\"valueLayout\":[]},"
                    + "{\"name\":\"AssetLookup\",\"memberPath\":[\"AssetLookup\"],\"kind\":3,\"elementTag\":0,\""
                    + "keyTag\":1,"
                    + "\"valueTag\":17,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":"
                    + "[],\"valueLayout\":[]},"
                    + "{\"name\":\"NodeLookup\",\"memberPath\":[\"NodeLookup\"],\"kind\":3,\"elementTag\":0,\"keyTag\":"
                    + "1,"
                    + "\"valueTag\":18,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":"
                    + "[],\"valueLayout\":[]},"
                    + "{\"name\":\"CameraLookup\",\"memberPath\":[\"CameraLookup\"],\"kind\":3,\"elementTag\":0,\""
                    + "keyTag\":1,"
                    + "\"valueTag\":18,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":"
                    + "[],\"valueLayout\":[]},"
                    + "{\"name\":\"AssetSet\",\"memberPath\":[\"AssetSet\"],\"kind\":4,\"elementTag\":17,\"keyTag\":0,"
                    + "\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":"
                    + "[],\"valueLayout\":[]},"
                    + "{\"name\":\"NodeSet\",\"memberPath\":[\"NodeSet\"],\"kind\":4,\"elementTag\":18,\"keyTag\":0,"
                    + "\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":"
                    + "[],\"valueLayout\":[]},"
                    + "{\"name\":\"CameraSet\",\"memberPath\":[\"CameraSet\"],\"kind\":4,\"elementTag\":18,\"keyTag\":"
                    + "0,"
                    + "\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":"
                    + "[],\"valueLayout\":[]},"
                    + "{\"name\":\"Seen\",\"memberPath\":[\"Seen\"],\"kind\":4,"
                    + setElementTagJson
                    + "\"keyTag\":0,"
                    + "\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":"
                    + "[],\"valueLayout\":[]}],\"aggregateFields\":[]}] }",
            }
        );

        WriteFixtureAssembly(assembly, dll);
        File.Copy(Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"), Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }
}
