using Mono.Cecil;
using Mono.Cecil.Cil;
using Xunit;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{
    [Theory]
    [InlineData("array", 9, "V2Array", "System.Numerics.Vector2", 8)]
    [InlineData("list", 10, "V3List", "System.Numerics.Vector3", 9)]
    [InlineData("dictionary-key", 9, "V4ToQuaternion", "System.Numerics.Vector4", 10)]
    [InlineData("dictionary-value", 10, "V4ToQuaternion", "System.Numerics.Quaternion", 11)]
    [InlineData("set", 8, "QuaternionSet", "System.Numerics.Quaternion", 11)]
    public void Tier47_math_struct_collection_manifest_rejects_type_tag_skew(
        string target,
        byte wrongTag,
        string fieldName,
        string compiledType,
        byte actualTag
    )
    {
        var dll = target switch
        {
            "array" => BuildTier47MathCollectionFixtureAssembly(arrayElementTag: wrongTag),
            "list" => BuildTier47MathCollectionFixtureAssembly(listElementTag: wrongTag),
            "dictionary-key" => BuildTier47MathCollectionFixtureAssembly(dictionaryKeyTag: wrongTag),
            "dictionary-value" => BuildTier47MathCollectionFixtureAssembly(dictionaryValueTag: wrongTag),
            "set" => BuildTier47MathCollectionFixtureAssembly(setElementTag: wrongTag),
            _ => throw new ArgumentOutOfRangeException(nameof(target), target, null),
        };

        var error = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        string role = target switch
        {
            "dictionary-key" => "key",
            "dictionary-value" => "value",
            _ => "element",
        };
        Assert.Contains(fieldName, error.Message);
        Assert.Contains($"compiled {role} type '{compiledType}'", error.Message);
        Assert.Contains($"maps to tag {actualTag}", error.Message);
    }

    [Fact]
    public void Tier47_woven_math_struct_collection_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        var unwoven = BuildTier47MathCollectionFixtureAssembly();
        var woven = BuildTier47MathCollectionFixtureAssembly();
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));

        Assert.Empty(RunIlVerify(ilverify, unwoven));
        Assert.Empty(RunIlVerify(ilverify, woven));
    }

    [Fact]
    public void real_compiler_aggregate_collection_roles_generate_canonical_codecs()
    {
        var dll = StageAggregateCompilerFixture(AggregateCollectionManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(AggregateCollectionScriptFqn);
        Assert.DoesNotContain(script.Fields, field =>
            field.Name is "Values" or "Items" or "ByKey" or "ByValue" or "NodesByKey" or "NodesById" or "Keys"
        );

        Assert.Equal(
            1,
            CountCalls(
                script.Methods.Single(method => method.Name == "<Values>k__ArrayGet").Body.Instructions,
                "ReadAggregateArrayElement"
            )
        );
        Assert.Equal(
            1,
            CountCalls(
                script.Methods.Single(method => method.Name == "<Values>k__ArraySet").Body.Instructions,
                "WriteAggregateArrayElement"
            )
        );
        Assert.Equal(
            1,
            CountCalls(
                script.Methods.Single(method => method.Name == "<Items>k__ListShim").Body.Instructions,
                "CreateAggregateListShim"
            )
        );
        Assert.Equal(
            1,
            CountCalls(
                script.Methods.Single(method => method.Name == "<ByKey>k__DictionaryShim").Body.Instructions,
                "CreateAggregateDictionaryShim"
            )
        );
        Assert.Equal(
            1,
            CountCalls(
                script.Methods.Single(method => method.Name == "<ByValue>k__DictionaryShim").Body.Instructions,
                "CreateAggregateDictionaryShim"
            )
        );
        Assert.Equal(
            1,
            CountCalls(
                script.Methods.Single(method => method.Name == "<NodesByKey>k__DictionaryShim").Body.Instructions,
                "CreateAggregateDictionaryShim"
            )
        );
        Assert.Equal(
            1,
            CountCalls(
                script.Methods.Single(method => method.Name == "<NodesById>k__DictionaryShim").Body.Instructions,
                "CreateNodeRefDictionaryShim"
            )
        );
        Assert.Equal(
            1,
            CountCalls(
                script.Methods.Single(method => method.Name == "<Keys>k__HashSetShim").Body.Instructions,
                "CreateAggregateHashSetShim"
            )
        );

        MethodDefinition[] codecs = script
            .Methods.Where(method =>
                method.Name.Contains("AggregateEncode", StringComparison.Ordinal)
                || method.Name.Contains("AggregateDecode", StringComparison.Ordinal)
            )
            .ToArray();
        Assert.Equal(12, codecs.Length);
        Assert.All(codecs, method => Assert.True(method.IsStatic));
        Assert.All(codecs.Where(method => method.Name.Contains("Encode", StringComparison.Ordinal)), method =>
            Assert.Equal(1, CountCalls(method.Body.Instructions, "BeginAggregateWrite"))
        );
        Assert.All(codecs.Where(method => method.Name.Contains("Decode", StringComparison.Ordinal)), method =>
            Assert.Equal(1, CountCalls(method.Body.Instructions, "BeginAggregateRead"))
        );

        TypeDefinition key = woven.MainModule.GetType("Acacia.Weaver.TestFixtures.AggregateKey");
        FieldDefinition weight = key.Fields.Single(field => field.Name == "_weight");
        Assert.True(weight.IsPrivate);
        Assert.Contains(key.Methods, method => method.Name == "<_weight>k__AcaciaAggregateGet");
        Assert.Contains(key.Methods, method => method.Name == "<_weight>k__AcaciaAggregateSet");

        MethodDefinition exercise = script.Methods.Single(method => method.Name == "Exercise");
        Assert.DoesNotContain(exercise.Body.Instructions, instruction =>
            instruction.Operand is FieldReference field
            && field.Name is "Values" or "Items" or "ByKey" or "ByValue" or "Keys"
        );
        MethodDefinition mixed = script.Methods.Single(method => method.Name == "ExerciseMixed");
        Assert.DoesNotContain(mixed.Body.Instructions, instruction =>
            instruction.Operand is FieldReference field && field.Name is "NodesByKey" or "NodesById"
        );
    }

    [Theory]
    [InlineData("missing", "elementLayout is empty")]
    [InlineData("path", "names missing instance field")]
    [InlineData("tag", "compiled type 'System.Int32' maps to tag 1")]
    public void aggregate_collection_layout_skew_is_rejected(string flaw, string expected)
    {
        var dll = StageAggregateCompilerFixture(AggregateCollectionManifest(flaw));
        var error = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(expected, error.Message);
    }

    [Fact]
    public void aggregate_collection_rejects_nonserializable_intermediate_node()
    {
        var dll = StageAggregateCompilerFixture(AggregateIntermediateCollectionManifest());
        var error = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("non-[Serializable] intermediate aggregate", error.Message);
        Assert.Contains("Nested", error.Message);
    }

    [Fact]
    public void aggregate_rejects_foreign_same_name_serialize_field_attribute()
    {
        const string spoofedField =
            "{\"name\":\"Settings.Spoofed\",\"rustType\":\"test\","
            + "\"memberPath\":[\"Settings\",\"Spoofed\"],\"size\":4,\"align\":4,"
            + "\"typeTag\":1,\"hasInitializer\":false,\"defaultValue\":0},";
        string manifest = AggregateRootManifest()
            .Replace("\"fixedFields\":[", "\"fixedFields\":[" + spoofedField, StringComparison.Ordinal);
        string dll = StageAggregateCompilerFixture(manifest);
        AddForeignAggregateIdentity(dll, addSerializeField: true, addAssetRef: false);

        WeaverException error = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("Spoofed", error.Message);
        Assert.Contains("missing instance field", error.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void aggregate_rejects_foreign_same_name_asset_ref_type()
    {
        const string spoofedField =
            "{\"name\":\"Settings.SpoofAsset\",\"rustType\":\"test\","
            + "\"memberPath\":[\"Settings\",\"SpoofAsset\"],\"size\":16,\"align\":1,"
            + "\"typeTag\":17,\"hasInitializer\":false,\"defaultValue\":null},";
        string manifest = AggregateRootManifest()
            .Replace("\"fixedFields\":[", "\"fixedFields\":[" + spoofedField, StringComparison.Ordinal);
        string dll = StageAggregateCompilerFixture(manifest);
        AddForeignAggregateIdentity(dll, addSerializeField: false, addAssetRef: true);

        WeaverException error = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("SpoofAsset", error.Message);
        Assert.Contains("tag 17", error.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void real_compiler_aggregate_root_is_fresh_by_value_and_rewrites_deep_mutations()
    {
        var dll = StageAggregateCompilerFixture(AggregateRootManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(AggregateRootScriptFqn);
        Assert.DoesNotContain(script.Fields, field => field.Name == "Settings");
        AssertFirstFieldIdArgument(
            script.Methods.Single(method => method.Name == "<Settings__secret>k__AggregateLeafGet"),
            "ReadFixedField",
            1
        );
        AssertFieldIdArgument(
            script.Methods.Single(method => method.Name == "<Settings_Samples>k__AggregateArraySnapshot"),
            "IsDynamicCollectionNull",
            8
        );
        AssertFieldIdArgument(
            script.Methods.Single(method => method.Name == "<Settings_Labels>k__AggregateCollectionSnapshot"),
            "IsDynamicCollectionNull",
            6
        );
        AssertFieldIdArgument(
            script.Methods.Single(method => method.Name == "<Settings_Names>k__AggregateCollectionSnapshot"),
            "IsDynamicCollectionNull",
            7
        );
        AssertFieldIdArgument(
            script.Methods.Single(method => method.Name == "<Settings_Seen>k__AggregateCollectionSnapshot"),
            "IsDynamicCollectionNull",
            9
        );
        PropertyDefinition property = Assert.Single(script.Properties, property => property.Name == "Settings");
        Assert.NotNull(property.GetMethod);
        Assert.NotNull(property.SetMethod);

        MethodDefinition getter = property.GetMethod;
        MethodDefinition setter = property.SetMethod;
        Assert.True(CountCallsContaining(getter.Body.Instructions, "AggregateLeafGet") >= 3);
        Assert.Equal(1, CountCallsContaining(getter.Body.Instructions, "AggregateArraySnapshot"));
        Assert.True(CountCallsContaining(getter.Body.Instructions, "AggregateCollectionSnapshot") >= 3);
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "BeginAggregateRootWrite"));
        Assert.Equal(5, CountCalls(setter.Body.Instructions, "StageValue"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "StageArrayValue"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "StageListStrings"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "StageDictionaryValue"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "StageHashSetValue"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "CommitAggregateRootWrite"));
        Assert.Equal(0, CountCallsContaining(setter.Body.Instructions, "AggregateLeafSet"));
        Assert.Equal(0, CountCallsContaining(setter.Body.Instructions, "SetAll"));
        Assert.Contains(setter.Body.Instructions, instruction => instruction.OpCode == OpCodes.Throw);

        MethodDefinition deepStore = script.Methods.Single(method => method.Name == "DeepStore");
        Assert.Equal(3, CountCalls(deepStore.Body.Instructions, "get_Settings"));
        Assert.Equal(0, CountCalls(deepStore.Body.Instructions, "set_Settings"));
        Assert.Equal(3, CountCallsContaining(deepStore.Body.Instructions, "AggregateAtomicWriteback"));
        Assert.Equal(0, CountCallsContaining(deepStore.Body.Instructions, "AggregateLeafSet"));
        Assert.DoesNotContain(deepStore.Body.Instructions, instruction =>
            instruction.Operand is FieldReference field && field.Name == "Settings"
        );

        MethodDefinition compound = script.Methods.Single(method => method.Name == "Compound");
        Assert.Equal(2, CountCalls(compound.Body.Instructions, "get_Settings"));
        Assert.Equal(0, CountCalls(compound.Body.Instructions, "set_Settings"));
        Assert.Equal(2, CountCallsContaining(compound.Body.Instructions, "AggregateAtomicWriteback"));
        Assert.Equal(0, CountCallsContaining(compound.Body.Instructions, "AggregateLeafSet"));
        Assert.DoesNotContain(compound.Body.Instructions, instruction =>
            instruction.Operand is FieldReference field && field.Name == "Settings"
        );

        MethodDefinition mutateCollections = script.Methods.Single(method => method.Name == "MutateCollections");
        Assert.Equal(4, CountCalls(mutateCollections.Body.Instructions, "get_Settings"));
        Assert.Equal(0, CountCalls(mutateCollections.Body.Instructions, "set_Settings"));
        Assert.Equal(4, CountCallsContaining(mutateCollections.Body.Instructions, "AggregateAtomicWriteback"));
        Assert.Equal(0, CountCalls(mutateCollections.Body.Instructions, "<Settings.Samples>k__ArraySetAll"));
        Assert.Equal(0, CountCalls(mutateCollections.Body.Instructions, "<Settings.Labels>k__ListSetAll"));
        Assert.Equal(0, CountCalls(mutateCollections.Body.Instructions, "<Settings.Names>k__DictionarySetAll"));
        Assert.Equal(0, CountCalls(mutateCollections.Body.Instructions, "<Settings.Seen>k__HashSetSetAll"));
        MethodDefinition[] snapshots = script
            .Methods.Where(method =>
                method.Name.Contains("AggregateArraySnapshot", StringComparison.Ordinal)
                || method.Name.Contains("AggregateCollectionSnapshot", StringComparison.Ordinal)
            )
            .ToArray();
        Assert.Equal(4, snapshots.Length);
        Assert.All(snapshots, method =>
            Assert.Equal(1, CountCalls(method.Body.Instructions, "IsDynamicCollectionNull"))
        );
        Assert.Contains(snapshots.SelectMany(method => method.Body.Instructions), instruction =>
            instruction.OpCode == OpCodes.Newarr
        );
        Assert.Contains(snapshots.SelectMany(method => method.Body.Instructions), instruction =>
            instruction.OpCode == OpCodes.Newobj
            && instruction.Operand is MethodReference constructor
            && constructor.DeclaringType.FullName.StartsWith(
                "System.Collections.Generic.List`1",
                StringComparison.Ordinal
            )
        );
        Assert.Contains(snapshots.SelectMany(method => method.Body.Instructions), instruction =>
            instruction.OpCode == OpCodes.Newobj
            && instruction.Operand is MethodReference constructor
            && constructor.DeclaringType.FullName.StartsWith(
                "System.Collections.Generic.Dictionary`2",
                StringComparison.Ordinal
            )
        );
        Assert.Contains(snapshots.SelectMany(method => method.Body.Instructions), instruction =>
            instruction.OpCode == OpCodes.Newobj
            && instruction.Operand is MethodReference constructor
            && constructor.DeclaringType.FullName.StartsWith(
                "System.Collections.Generic.HashSet`1",
                StringComparison.Ordinal
            )
        );

        Assert.Equal(
            1,
            CountCalls(script.Methods.Single(method => method.Name == "Snapshot").Body.Instructions, "get_Settings")
        );
        Assert.Equal(
            1,
            CountCalls(
                script.Methods.Single(method => method.Name == "LocalSnapshot").Body.Instructions,
                "get_Settings"
            )
        );
        Assert.Equal(
            1,
            CountCalls(script.Methods.Single(method => method.Name == "HasSettings").Body.Instructions, "get_Settings")
        );
        MethodDefinition mutatingGetter = script.Methods.Single(method => method.Name == "ReadMutatingGetter");
        Assert.Equal(1, CountCalls(mutatingGetter.Body.Instructions, "get_Settings"));
        Assert.Equal(1, CountCalls(mutatingGetter.Body.Instructions, "set_Settings"));
        MethodDefinition copyModifyWriteback = script.Methods.Single(method => method.Name == "CopyModifyWriteback");
        Assert.Equal(1, CountCalls(copyModifyWriteback.Body.Instructions, "get_Settings"));
        Assert.Equal(1, CountCalls(copyModifyWriteback.Body.Instructions, "set_Settings"));
        Assert.Equal(
            1,
            CountCalls(script.Methods.Single(method => method.Name == "Replace").Body.Instructions, "set_Settings")
        );
        Assert.Equal(
            1,
            CountCalls(script.Methods.Single(method => method.Name == "ReplaceNull").Body.Instructions, "set_Settings")
        );
        Assert.Equal(
            1,
            CountCalls(
                script.Methods.Single(method => method.Name == "ReplaceSubtype").Body.Instructions,
                "set_Settings"
            )
        );

        TypeDefinition root = woven.MainModule.GetType("Acacia.Weaver.TestFixtures.AggregateRoot");
        Assert.True(root.Fields.Single(field => field.Name == "_secret").IsPrivate);
        Assert.Contains(root.Methods, method => method.Name == "<_secret>k__AcaciaAggregateGet");
        Assert.Contains(root.Methods, method => method.Name == "<Acacia>k__AggregateCreate");
        TypeDefinition box = woven.MainModule.GetType("Acacia.Weaver.TestFixtures.AggregateBox`1");
        Assert.True(box.Fields.Single(field => field.Name == "_value").IsPrivate);
        Assert.Contains(box.Methods, method => method.Name == "<_value>k__AcaciaAggregateSet");
    }

    [Fact]
    public void Tier47_weaves_math_struct_collection_tags_through_value_forwarders_and_shims()
    {
        var dll = BuildTier47MathCollectionFixtureAssembly();
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(MathCollectionScriptFqn);
        Assert.NotNull(type);
        Assert.DoesNotContain(type.Fields, field =>
            field.Name is "V2Array" or "V3List" or "V4ToQuaternion" or "QuaternionSet"
        );

        var arrayGet = Assert.Single(type.Methods, method => method.Name == "<V2Array>k__ArrayGet");
        var arraySet = Assert.Single(type.Methods, method => method.Name == "<V2Array>k__ArraySet");
        var arrayLength = Assert.Single(type.Methods, method => method.Name == "<V2Array>k__ArrayLen");
        var arraySetAll = Assert.Single(type.Methods, method => method.Name == "<V2Array>k__ArraySetAll");
        Assert.Equal(1, CountCalls(arrayGet.Body.Instructions, "ReadArrayElementValue"));
        Assert.Equal(1, CountCalls(arraySet.Body.Instructions, "WriteArrayElementValue"));
        Assert.Equal(1, CountCalls(arrayLength.Body.Instructions, "ReadArrayLength"));
        Assert.Equal(1, CountCalls(arraySetAll.Body.Instructions, "WriteArrayValue"));
        Assert.Equal("System.Numerics.Vector2", arrayGet.ReturnType.FullName);
        Assert.Equal("System.Numerics.Vector2", arraySet.Parameters[1].ParameterType.FullName);
        Assert.True(HasLdcI4(arrayGet.Body.Instructions, 8));
        Assert.True(HasLdcI4(arraySet.Body.Instructions, 8));

        var listShim = Assert.Single(type.Methods, method => method.Name == "<V3List>k__ListShim");
        var listSetAll = Assert.Single(type.Methods, method => method.Name == "<V3List>k__ListSetAll");
        Assert.Single(type.Fields, field => field.Name == "<V3List>k__ListShimCache");
        Assert.Equal(1, CountCalls(listShim.Body.Instructions, "CreateListShim"));
        Assert.Equal(1, CountCalls(listSetAll.Body.Instructions, "WriteWholeListValue"));
        Assert.True(HasLdcI4(listShim.Body.Instructions, 9));
        Assert.True(HasLdcI4(listSetAll.Body.Instructions, 9));
        var listShimType = Assert.IsType<GenericInstanceType>(listShim.ReturnType);
        Assert.Equal("System.Numerics.Vector3", Assert.Single(listShimType.GenericArguments).FullName);

        var dictionaryShim = Assert.Single(type.Methods, method => method.Name == "<V4ToQuaternion>k__DictionaryShim");
        var dictionarySetAll = Assert.Single(type.Methods, method =>
            method.Name == "<V4ToQuaternion>k__DictionarySetAll"
        );
        Assert.Single(type.Fields, field => field.Name == "<V4ToQuaternion>k__DictionaryShimCache");
        Assert.Equal(1, CountCalls(dictionaryShim.Body.Instructions, "CreateDictionaryShim"));
        Assert.Equal(1, CountCalls(dictionarySetAll.Body.Instructions, "WriteWholeDictionaryValue"));
        Assert.True(HasLdcI4(dictionaryShim.Body.Instructions, 10));
        Assert.True(HasLdcI4(dictionaryShim.Body.Instructions, 11));
        Assert.True(HasLdcI4(dictionarySetAll.Body.Instructions, 10));
        Assert.True(HasLdcI4(dictionarySetAll.Body.Instructions, 11));
        var dictionaryShimType = Assert.IsType<GenericInstanceType>(dictionaryShim.ReturnType);
        Assert.Equal("System.Numerics.Vector4", dictionaryShimType.GenericArguments[0].FullName);
        Assert.Equal("System.Numerics.Quaternion", dictionaryShimType.GenericArguments[1].FullName);

        var setShim = Assert.Single(type.Methods, method => method.Name == "<QuaternionSet>k__HashSetShim");
        var setSetAll = Assert.Single(type.Methods, method => method.Name == "<QuaternionSet>k__HashSetSetAll");
        Assert.Single(type.Fields, field => field.Name == "<QuaternionSet>k__HashSetShimCache");
        Assert.Equal(1, CountCalls(setShim.Body.Instructions, "CreateHashSetShim"));
        Assert.Equal(1, CountCalls(setSetAll.Body.Instructions, "WriteWholeHashSetValue"));
        Assert.True(HasLdcI4(setShim.Body.Instructions, 11));
        Assert.True(HasLdcI4(setSetAll.Body.Instructions, 11));
        var setShimType = Assert.IsType<GenericInstanceType>(setShim.ReturnType);
        Assert.Equal("System.Numerics.Quaternion", Assert.Single(setShimType.GenericArguments).FullName);

        var exercise = type.Methods.Single(method => method.Name == "Exercise");
        Assert.Equal(1, CountCalls(exercise.Body.Instructions, "<V2Array>k__ArrayGet"));
        Assert.Equal(1, CountCalls(exercise.Body.Instructions, "<V2Array>k__ArraySet"));
        Assert.Equal(1, CountCalls(exercise.Body.Instructions, "<V2Array>k__ArrayLen"));
        Assert.Equal(1, CountCalls(exercise.Body.Instructions, "<V3List>k__ListShim"));
        Assert.Equal(1, CountCalls(exercise.Body.Instructions, "<V4ToQuaternion>k__DictionaryShim"));
        Assert.Equal(1, CountCalls(exercise.Body.Instructions, "<QuaternionSet>k__HashSetShim"));
        Assert.DoesNotContain(exercise.Body.Instructions, instruction =>
            instruction.Operand is MethodReference method
            && method.DeclaringType.Resolve()?.FullName
                is "System.Collections.Generic.List`1"
                    or DictionaryOpenTypeFullName
                    or HashSetOpenTypeFullName
        );

        var replace = type.Methods.Single(method => method.Name == "Replace");
        Assert.DoesNotContain(replace.Body.Instructions, instruction => instruction.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<V2Array>k__ArraySetAll"));
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<V3List>k__ListSetAll"));
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<V4ToQuaternion>k__DictionarySetAll"));
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<QuaternionSet>k__HashSetSetAll"));
    }
}
