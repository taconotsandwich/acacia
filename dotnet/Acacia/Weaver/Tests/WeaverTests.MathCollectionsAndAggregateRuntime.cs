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

    [Theory]
    [InlineData("array", 9, "V2Array", "System.Numerics.Vector2", 8)]
    [InlineData("list", 10, "V3List", "System.Numerics.Vector3", 9)]
    [InlineData("dictionary-key", 9, "V4ToQuaternion", "System.Numerics.Vector4", 10)]
    [InlineData("dictionary-value", 10, "V4ToQuaternion", "System.Numerics.Quaternion", 11)]
    [InlineData("set", 8, "QuaternionSet", "System.Numerics.Quaternion", 11)]
    public void Tier47_math_struct_collection_manifest_rejects_type_tag_skew(
        string target, byte wrongTag, string fieldName, string compiledType, byte actualTag)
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

        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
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
    public void SchemaV1_real_compiler_aggregate_collection_roles_generate_canonical_codecs()
    {
        var dll = StageAggregateCompilerFixture(AggregateCollectionManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(AggregateCollectionScriptFqn);
        Assert.DoesNotContain(script.Fields, field =>
            field.Name is "Values" or "Items" or "ByKey" or "ByValue" or "NodesByKey" or
                "NodesById" or "Keys");

        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "<Values>k__ArrayGet").Body.Instructions,
            "ReadAggregateArrayElement"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "<Values>k__ArraySet").Body.Instructions,
            "WriteAggregateArrayElement"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "<Items>k__ListShim").Body.Instructions,
            "CreateAggregateListShim"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "<ByKey>k__DictionaryShim").Body.Instructions,
            "CreateAggregateDictionaryShim"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "<ByValue>k__DictionaryShim").Body.Instructions,
            "CreateAggregateDictionaryShim"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "<NodesByKey>k__DictionaryShim").Body.Instructions,
            "CreateAggregateDictionaryShim"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "<NodesById>k__DictionaryShim").Body.Instructions,
            "CreateNodeRefDictionaryShim"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "<Keys>k__HashSetShim").Body.Instructions,
            "CreateAggregateHashSetShim"));

        MethodDefinition[] codecs = script.Methods.Where(method =>
            method.Name.Contains("AggregateEncode", StringComparison.Ordinal) ||
            method.Name.Contains("AggregateDecode", StringComparison.Ordinal)).ToArray();
        Assert.Equal(12, codecs.Length);
        Assert.All(codecs, method => Assert.True(method.IsStatic));
        Assert.All(codecs.Where(method => method.Name.Contains("Encode", StringComparison.Ordinal)),
            method => Assert.Equal(1, CountCalls(method.Body.Instructions, "BeginAggregateWrite")));
        Assert.All(codecs.Where(method => method.Name.Contains("Decode", StringComparison.Ordinal)),
            method => Assert.Equal(1, CountCalls(method.Body.Instructions, "BeginAggregateRead")));

        TypeDefinition key = woven.MainModule.GetType("Acacia.Weaver.TestFixtures.AggregateKey");
        FieldDefinition weight = key.Fields.Single(field => field.Name == "_weight");
        Assert.True(weight.IsPrivate);
        Assert.Contains(key.Methods, method => method.Name == "<_weight>k__AcaciaAggregateGet");
        Assert.Contains(key.Methods, method => method.Name == "<_weight>k__AcaciaAggregateSet");

        MethodDefinition exercise = script.Methods.Single(method => method.Name == "Exercise");
        Assert.DoesNotContain(exercise.Body.Instructions, instruction =>
            instruction.Operand is FieldReference field &&
            field.Name is "Values" or "Items" or "ByKey" or "ByValue" or "Keys");
        MethodDefinition mixed = script.Methods.Single(method => method.Name == "ExerciseMixed");
        Assert.DoesNotContain(mixed.Body.Instructions, instruction =>
            instruction.Operand is FieldReference field &&
            field.Name is "NodesByKey" or "NodesById");
    }

    [Theory]
    [InlineData("missing", "elementLayout is empty")]
    [InlineData("path", "names missing instance field")]
    [InlineData("tag", "compiled type 'System.Int32' maps to tag 1")]
    public void SchemaV1_aggregate_collection_layout_skew_is_rejected(
        string flaw, string expected)
    {
        var dll = StageAggregateCompilerFixture(AggregateCollectionManifest(flaw));
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(expected, error.Message);
    }

    [Fact]
    public void SchemaV1_aggregate_collection_rejects_nonserializable_intermediate_node()
    {
        var dll = StageAggregateCompilerFixture(AggregateIntermediateCollectionManifest());
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("non-[Serializable] intermediate aggregate", error.Message);
        Assert.Contains("Nested", error.Message);
    }

    [Fact]
    public void SchemaV1_aggregate_rejects_foreign_same_name_serialize_field_attribute()
    {
        const string spoofedField =
            "{\"name\":\"Settings.Spoofed\",\"rustType\":\"test\"," +
            "\"memberPath\":[\"Settings\",\"Spoofed\"],\"size\":4,\"align\":4," +
            "\"typeTag\":1,\"hasInitializer\":false,\"defaultValue\":0},";
        string manifest = AggregateRootManifest().Replace(
            "\"fixedFields\":[",
            "\"fixedFields\":[" + spoofedField,
            StringComparison.Ordinal);
        string dll = StageAggregateCompilerFixture(manifest);
        AddForeignAggregateIdentity(dll, addSerializeField: true, addAssetRef: false);

        WeaverException error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("Spoofed", error.Message);
        Assert.Contains("missing instance field", error.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void SchemaV1_aggregate_rejects_foreign_same_name_asset_ref_type()
    {
        const string spoofedField =
            "{\"name\":\"Settings.SpoofAsset\",\"rustType\":\"test\"," +
            "\"memberPath\":[\"Settings\",\"SpoofAsset\"],\"size\":16,\"align\":1," +
            "\"typeTag\":17,\"hasInitializer\":false,\"defaultValue\":null},";
        string manifest = AggregateRootManifest().Replace(
            "\"fixedFields\":[",
            "\"fixedFields\":[" + spoofedField,
            StringComparison.Ordinal);
        string dll = StageAggregateCompilerFixture(manifest);
        AddForeignAggregateIdentity(dll, addSerializeField: false, addAssetRef: true);

        WeaverException error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("SpoofAsset", error.Message);
        Assert.Contains("tag 17", error.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void SchemaV1_real_compiler_aggregate_root_is_fresh_by_value_and_rewrites_deep_mutations()
    {
        var dll = StageAggregateCompilerFixture(AggregateRootManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(AggregateRootScriptFqn);
        Assert.DoesNotContain(script.Fields, field => field.Name == "Settings");
        AssertFirstFieldIdArgument(
            script.Methods.Single(method =>
                method.Name == "<Settings__secret>k__AggregateLeafGet"),
            "ReadFixedField",
            1);
        AssertFieldIdArgument(
            script.Methods.Single(method =>
                method.Name == "<Settings_Samples>k__AggregateArraySnapshot"),
            "IsDynamicCollectionNull",
            8);
        AssertFieldIdArgument(
            script.Methods.Single(method =>
                method.Name == "<Settings_Labels>k__AggregateCollectionSnapshot"),
            "IsDynamicCollectionNull",
            6);
        AssertFieldIdArgument(
            script.Methods.Single(method =>
                method.Name == "<Settings_Names>k__AggregateCollectionSnapshot"),
            "IsDynamicCollectionNull",
            7);
        AssertFieldIdArgument(
            script.Methods.Single(method =>
                method.Name == "<Settings_Seen>k__AggregateCollectionSnapshot"),
            "IsDynamicCollectionNull",
            9);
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
        Assert.Contains(setter.Body.Instructions, instruction =>
            instruction.OpCode == OpCodes.Throw);

        MethodDefinition deepStore = script.Methods.Single(method => method.Name == "DeepStore");
        Assert.Equal(3, CountCalls(deepStore.Body.Instructions, "get_Settings"));
        Assert.Equal(0, CountCalls(deepStore.Body.Instructions, "set_Settings"));
        Assert.Equal(3, CountCallsContaining(
            deepStore.Body.Instructions, "AggregateAtomicWriteback"));
        Assert.Equal(0, CountCallsContaining(deepStore.Body.Instructions, "AggregateLeafSet"));
        Assert.DoesNotContain(deepStore.Body.Instructions, instruction =>
            instruction.Operand is FieldReference field && field.Name == "Settings");

        MethodDefinition compound = script.Methods.Single(method => method.Name == "Compound");
        Assert.Equal(2, CountCalls(compound.Body.Instructions, "get_Settings"));
        Assert.Equal(0, CountCalls(compound.Body.Instructions, "set_Settings"));
        Assert.Equal(2, CountCallsContaining(
            compound.Body.Instructions, "AggregateAtomicWriteback"));
        Assert.Equal(0, CountCallsContaining(compound.Body.Instructions, "AggregateLeafSet"));
        Assert.DoesNotContain(compound.Body.Instructions, instruction =>
            instruction.Operand is FieldReference field && field.Name == "Settings");

        MethodDefinition mutateCollections = script.Methods.Single(
            method => method.Name == "MutateCollections");
        Assert.Equal(4, CountCalls(mutateCollections.Body.Instructions, "get_Settings"));
        Assert.Equal(0, CountCalls(mutateCollections.Body.Instructions, "set_Settings"));
        Assert.Equal(4, CountCallsContaining(
            mutateCollections.Body.Instructions, "AggregateAtomicWriteback"));
        Assert.Equal(0, CountCalls(
            mutateCollections.Body.Instructions, "<Settings.Samples>k__ArraySetAll"));
        Assert.Equal(0, CountCalls(
            mutateCollections.Body.Instructions, "<Settings.Labels>k__ListSetAll"));
        Assert.Equal(0, CountCalls(
            mutateCollections.Body.Instructions, "<Settings.Names>k__DictionarySetAll"));
        Assert.Equal(0, CountCalls(
            mutateCollections.Body.Instructions, "<Settings.Seen>k__HashSetSetAll"));
        MethodDefinition[] snapshots = script.Methods.Where(method =>
            method.Name.Contains("AggregateArraySnapshot", StringComparison.Ordinal) ||
            method.Name.Contains("AggregateCollectionSnapshot", StringComparison.Ordinal)).ToArray();
        Assert.Equal(4, snapshots.Length);
        Assert.All(snapshots, method =>
            Assert.Equal(1, CountCalls(method.Body.Instructions, "IsDynamicCollectionNull")));
        Assert.Contains(snapshots.SelectMany(method => method.Body.Instructions), instruction =>
            instruction.OpCode == OpCodes.Newarr);
        Assert.Contains(snapshots.SelectMany(method => method.Body.Instructions), instruction =>
            instruction.OpCode == OpCodes.Newobj && instruction.Operand is MethodReference constructor &&
            constructor.DeclaringType.FullName.StartsWith(
                "System.Collections.Generic.List`1", StringComparison.Ordinal));
        Assert.Contains(snapshots.SelectMany(method => method.Body.Instructions), instruction =>
            instruction.OpCode == OpCodes.Newobj && instruction.Operand is MethodReference constructor &&
            constructor.DeclaringType.FullName.StartsWith(
                "System.Collections.Generic.Dictionary`2", StringComparison.Ordinal));
        Assert.Contains(snapshots.SelectMany(method => method.Body.Instructions), instruction =>
            instruction.OpCode == OpCodes.Newobj && instruction.Operand is MethodReference constructor &&
            constructor.DeclaringType.FullName.StartsWith(
                "System.Collections.Generic.HashSet`1", StringComparison.Ordinal));

        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "Snapshot").Body.Instructions,
            "get_Settings"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "LocalSnapshot").Body.Instructions,
            "get_Settings"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "HasSettings").Body.Instructions,
            "get_Settings"));
        MethodDefinition mutatingGetter = script.Methods.Single(
            method => method.Name == "ReadMutatingGetter");
        Assert.Equal(1, CountCalls(mutatingGetter.Body.Instructions, "get_Settings"));
        Assert.Equal(1, CountCalls(mutatingGetter.Body.Instructions, "set_Settings"));
        MethodDefinition copyModifyWriteback = script.Methods.Single(
            method => method.Name == "CopyModifyWriteback");
        Assert.Equal(1, CountCalls(copyModifyWriteback.Body.Instructions, "get_Settings"));
        Assert.Equal(1, CountCalls(copyModifyWriteback.Body.Instructions, "set_Settings"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "Replace").Body.Instructions,
            "set_Settings"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "ReplaceNull").Body.Instructions,
            "set_Settings"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "ReplaceSubtype").Body.Instructions,
            "set_Settings"));

        TypeDefinition root = woven.MainModule.GetType("Acacia.Weaver.TestFixtures.AggregateRoot");
        Assert.True(root.Fields.Single(field => field.Name == "_secret").IsPrivate);
        Assert.Contains(root.Methods, method => method.Name == "<_secret>k__AcaciaAggregateGet");
        Assert.Contains(root.Methods, method => method.Name == "<Acacia>k__AggregateCreate");
        TypeDefinition box = woven.MainModule.GetType("Acacia.Weaver.TestFixtures.AggregateBox`1");
        Assert.True(box.Fields.Single(field => field.Name == "_value").IsPrivate);
        Assert.Contains(box.Methods, method => method.Name == "<_value>k__AcaciaAggregateSet");
    }
}
