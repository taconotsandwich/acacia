using System.Runtime.Loader;
using System.Text.Json.Nodes;
using Acacia.Weaver.Passes;
using Mono.Cecil;
using Mono.Cecil.Cil;
using Xunit;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{

    [Fact]
    public void SchemaV1_reference_dictionary_supports_aggregate_keys_without_rid_leaves()
    {
        var dll = StageAggregateCompilerFixture(
            AggregateKeyReferenceDictionaryManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(ReferenceScriptType);
        Assert.DoesNotContain(
            script.Fields,
            field => field.Name == "AggregateKeyPayloadMap");
        MethodDefinition shim = script.Methods.Single(
            method => method.Name == "<AggregateKeyPayloadMap>k__DictionaryShim");
        MethodDefinition setAll = script.Methods.Single(
            method => method.Name == "<AggregateKeyPayloadMap>k__DictionarySetAll");
        Assert.Equal(
            1,
            CountCalls(shim.Body.Instructions, "CreateSerializedReferenceDictionaryValueShim"));
        Assert.Equal(
            1,
            CountCalls(setAll.Body.Instructions, "WriteWholeSerializedReferenceDictionary"));
        Assert.Equal(2, shim.Body.Instructions.Count(instruction =>
            instruction.OpCode == OpCodes.Ldftn));
        Assert.Equal(2, setAll.Body.Instructions.Count(instruction =>
            instruction.OpCode == OpCodes.Ldftn));
    }

    [Theory]
    [InlineData(false, "cannot use direct reference dictionary key tag 20")]
    [InlineData(true, "cannot contain reference RID leaves in a dictionary key layout")]
    public void SchemaV1_rid_dictionary_keys_remain_schema_rejections(
        bool nested,
        string expected)
    {
        JsonObject root = JsonNode.Parse(AggregateKeyReferenceDictionaryManifest())!
            .AsObject();
        JsonObject field = root["types"]![0]!["dynamicFields"]![0]!.AsObject();
        if (nested)
        {
            JsonObject leaf = field["keyLayout"]![0]!.AsObject();
            leaf["tag"] = 20;
            leaf["referenceContract"] = ReferenceContractJson();
        }
        else
        {
            field["keyTag"] = 20;
            field["keyLayout"] = new JsonArray();
        }

        var dll = StageAggregateCompilerFixture(root.ToJsonString());
        WeaverException error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(expected, error.Message, StringComparison.Ordinal);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void SchemaV1_valid_aggregate_leaf_rid_contract_emits_graph_aware_array_accessors()
    {
        var dll = StageAggregateCompilerFixture(DynamicReferenceManifest(aggregateElement: true));
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(ReferenceScriptType);
        MethodDefinition getter = script.Methods.Single(
            method => method.Name == "<Holders>k__ArrayGet");
        MethodDefinition setter = script.Methods.Single(
            method => method.Name == "<Holders>k__ArraySet");
        MethodDefinition length = script.Methods.Single(
            method => method.Name == "<Holders>k__ArrayLen");
        MethodDefinition setAll = script.Methods.Single(
            method => method.Name == "<Holders>k__ArraySetAll");
        Assert.Equal(
            1,
            CountCalls(getter.Body.Instructions, "ReadReferenceAggregateArrayElement"));
        Assert.Equal(
            1,
            CountCalls(setter.Body.Instructions, "WriteReferenceAggregateArrayElement"));
        Assert.Equal(
            1,
            CountCalls(length.Body.Instructions, "ReadReferenceAggregateArrayLength"));
        Assert.Equal(
            1,
            CountCalls(setAll.Body.Instructions, "WriteWholeReferenceAggregateArray"));
        MethodDefinition encode = script.Methods.Single(method =>
            method.Name.Contains("AggregateReferenceEncode", StringComparison.Ordinal));
        MethodDefinition decode = script.Methods.Single(method =>
            method.Name.Contains("AggregateReferenceDecode", StringComparison.Ordinal));
        Assert.Equal(1, CountCalls(encode.Body.Instructions, "WriteSerializedReference"));
        Assert.Equal(1, CountCalls(decode.Body.Instructions, "ReadSerializedReference"));
        Assert.NotNull(Weaver.Inspect(dll));
    }

    [Theory]
    [InlineData(
        "HolderList",
        2,
        "<HolderList>k__ListShim",
        "CreateReferenceAggregateListShim",
        "<HolderList>k__ListSetAll",
        "WriteWholeReferenceAggregateList")]
    [InlineData(
        "HolderMap",
        3,
        "<HolderMap>k__DictionaryShim",
        "CreateReferenceAggregateDictionaryValueShim",
        "<HolderMap>k__DictionarySetAll",
        "WriteWholeReferenceAggregateDictionary")]
    [InlineData(
        "HolderSet",
        4,
        "<HolderSet>k__HashSetShim",
        "CreateReferenceAggregateHashSetShim",
        "<HolderSet>k__HashSetSetAll",
        "WriteWholeReferenceAggregateHashSet")]
    public void SchemaV1_script_rid_aggregate_collection_roles_use_graph_backend(
        string fieldName,
        int kind,
        string getterName,
        string createName,
        string setterName,
        string writeName)
    {
        JsonObject root = JsonNode.Parse(DynamicReferenceManifest(aggregateElement: true))!
            .AsObject();
        JsonObject field = root["types"]![0]!["dynamicFields"]![0]!.AsObject();
        JsonArray layout = field["elementLayout"]!.AsArray();
        field["name"] = fieldName;
        field["memberPath"] = new JsonArray(fieldName);
        field["kind"] = kind;
        if (kind == 3)
        {
            field["elementTag"] = 0;
            field["keyTag"] = 13;
            field["valueTag"] = 19;
            field["elementLayout"] = new JsonArray();
            field["valueLayout"] = layout.DeepClone();
        }

        var dll = StageAggregateCompilerFixture(root.ToJsonString());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(ReferenceScriptType);
        Assert.Equal(
            1,
            CountCalls(
                script.Methods.Single(method => method.Name == getterName).Body.Instructions,
                createName));
        Assert.Equal(
            1,
            CountCalls(
                script.Methods.Single(method => method.Name == setterName).Body.Instructions,
                writeName));
    }

    [Fact]
    public void SchemaV1_script_nested_rid_aggregate_collections_share_one_root_batch()
    {
        var dll = StageAggregateCompilerFixture(
            NestedScriptReferenceAggregateManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(ReferenceScriptType);
        Assert.DoesNotContain(
            script.Fields,
            field => field.Name == "AggregateCollections");
        PropertyDefinition aggregate = script.Properties.Single(
            property => property.Name == "AggregateCollections");
        Assert.Equal(
            1,
            CountCalls(aggregate.SetMethod.Body.Instructions, "BeginAggregateRootWrite"));
        Assert.Equal(
            1,
            CountCalls(aggregate.SetMethod.Body.Instructions, "StageSerializedReference"));
        Assert.Equal(
            1,
            CountCalls(aggregate.SetMethod.Body.Instructions, "StageArrayReferenceAggregate"));
        Assert.Equal(
            1,
            CountCalls(aggregate.SetMethod.Body.Instructions, "StageListReferenceAggregate"));
        Assert.Equal(
            1,
            CountCalls(
                aggregate.SetMethod.Body.Instructions,
                "StageDictionaryReferenceAggregate"));
        Assert.Equal(
            1,
            CountCalls(aggregate.SetMethod.Body.Instructions, "StageHashSetReferenceAggregate"));
        Assert.Equal(
            1,
            CountCalls(aggregate.SetMethod.Body.Instructions, "CommitAggregateRootWrite"));
    }

    [Fact]
    public void SchemaV1_reference_object_rid_aggregate_roles_emit_graph_aware_views_and_capture()
    {
        var dll = StageAggregateCompilerFixture(
            StatefulReferenceAggregateRoleManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using (var woven = AssemblyDefinition.ReadAssembly(dll))
        {
            TypeDefinition reference = woven.MainModule.GetType(
                StatefulReferenceImplementationType);
            Assert.Equal(
                1,
                CountCalls(
                    reference.Methods.Single(method =>
                        method.Name ==
                        "<AggregateReferenceArray>k__ReferenceArrayGet").Body.Instructions,
                    "ReadReferenceObjectReferenceAggregateArrayElement"));
            Assert.Equal(
                1,
                CountCalls(
                    reference.Methods.Single(method =>
                        method.Name ==
                        "<AggregateReferenceList>k__ReferenceListView").Body.Instructions,
                    "CreateReferenceObjectReferenceAggregateListView"));
            Assert.Equal(
                1,
                CountCalls(
                    reference.Methods.Single(method =>
                        method.Name ==
                        "<AggregateReferenceMap>k__ReferenceDictionaryView").Body.Instructions,
                    "CreateReferenceObjectReferenceAggregateDictionaryValueView"));
            Assert.Equal(
                1,
                CountCalls(
                    reference.Methods.Single(method =>
                        method.Name ==
                        "<AggregateReferenceSet>k__ReferenceHashSetView").Body.Instructions,
                    "CreateReferenceObjectReferenceAggregateHashSetView"));
            Assert.Equal(
                4,
                reference.Methods.Count(method =>
                    method.Name.EndsWith("k__ReferenceValueEncode", StringComparison.Ordinal) &&
                    CountCalls(
                        method.Body.Instructions,
                        "WriteReferenceAggregateCollectionValue") == 1));
        }

        var loadContext = new AssemblyLoadContext(
            "acacia-reference-aggregate-roles-" + Guid.NewGuid().ToString("N"),
            isCollectible: true);
        loadContext.Resolving += (_, name) =>
            name.Name == "Acacia.Engine" ? typeof(Acacia.Engine.AcaciaScript).Assembly : null;
        try
        {
            System.Reflection.Assembly runtimeAssembly =
                loadContext.LoadFromAssemblyPath(dll);
            Type referenceType = runtimeAssembly.GetType(
                StatefulReferenceImplementationType,
                throwOnError: true)!;
            Type holderType = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.ReferenceHolder",
                throwOnError: true)!;
            object root = Activator.CreateInstance(referenceType)!;
            object child = Activator.CreateInstance(referenceType)!;
            referenceType.GetMethod("WriteNext")!.Invoke(child, new[] { root });
            object holder = Activator.CreateInstance(holderType)!;
            holderType.GetField("Nested")!.SetValue(holder, child);

            referenceType.GetMethod("WriteAggregateReferenceArray")!.Invoke(
                root,
                new object[] { 0, holder });
            referenceType.GetMethod("AddAggregateReferenceList")!.Invoke(
                root,
                new[] { holder });
            referenceType.GetMethod("WriteAggregateReferenceMap")!.Invoke(
                root,
                new object[] { "x", holder });
            Assert.True((bool)referenceType.GetMethod("AddAggregateReferenceSet")!.Invoke(
                root,
                new[] { holder })!);
            Assert.False((bool)referenceType.GetMethod("AddAggregateReferenceSet")!.Invoke(
                root,
                new[] { holder })!);
            Assert.True((bool)referenceType.GetMethod("ContainsAggregateReferenceSet")!.Invoke(
                root,
                new[] { holder })!);

            System.Reflection.Assembly engine = typeof(Acacia.Engine.AcaciaScript).Assembly;
            Type graphType = engine.GetType(
                "Acacia.Engine.ScriptReferenceGraphCapture",
                throwOnError: true)!;
            object graph = Activator.CreateInstance(
                graphType,
                System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.NonPublic,
                binder: null,
                args: new object[] { 1UL, 0UL },
                culture: null)!;
            object captured = graphType.GetMethod(
                "Capture",
                System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.NonPublic)!.Invoke(graph, new[] { root })!;
            Array nodes = (Array)captured.GetType().GetProperty("Nodes")!.GetValue(captured)!;
            Assert.Equal(2, nodes.Length);
            object rootNode = nodes.GetValue(0)!;
            Dictionary<string, byte[]> payloads = CapturedDynamicPayloads(rootNode);
            Assert.Equal(1, BitConverter.ToInt32(payloads["AggregateReferenceArray"], 0));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["AggregateReferenceArray"], 8));
            Assert.Equal(1, BitConverter.ToInt32(payloads["AggregateReferenceList"], 0));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["AggregateReferenceList"], 8));
            Assert.Equal(1, BitConverter.ToInt32(payloads["AggregateReferenceMap"], 0));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["AggregateReferenceMap"], 13));
            Assert.Equal(1, BitConverter.ToInt32(payloads["AggregateReferenceSet"], 0));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["AggregateReferenceSet"], 8));
        }
        finally
        {
            loadContext.Unload();
        }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void SchemaV1_dynamic_rid_contract_must_match_compiled_role_type(bool aggregateElement)
    {
        JsonObject root = JsonNode.Parse(DynamicReferenceManifest(aggregateElement))!.AsObject();
        JsonObject contract = aggregateElement
            ? root["types"]![0]!["dynamicFields"]![0]!["elementLayout"]![0]!["referenceContract"]!
                .AsObject()
            : root["types"]![0]!["dynamicFields"]![0]!["referenceContract"]!.AsObject();
        const string alternateContract =
            "Acacia.Weaver.TestFixtures.IAlternateReferencePayload";
        contract["declaredType"] = alternateContract;

        var dll = StageAggregateCompilerFixture(root.ToJsonString());
        WeaverException error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));

        Assert.Contains(
            $"does not exactly match manifest contract '{alternateContract}'",
            error.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void SchemaV1_aggregate_rid_layout_path_must_resolve_before_runtime_gate()
    {
        JsonObject root = JsonNode.Parse(DynamicReferenceManifest(aggregateElement: true))!
            .AsObject();
        root["types"]![0]!["dynamicFields"]![0]!["elementLayout"]![0]!["path"] =
            "Missing";

        var dll = StageAggregateCompilerFixture(root.ToJsonString());
        WeaverException error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));

        Assert.Contains("RID layout path 'Missing' names missing serialized field", error.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Theory]
    [InlineData("fixed")]
    [InlineData("dynamic")]
    [InlineData("layout")]
    public void SchemaV1_non_rid_roles_require_null_reference_contract(string role)
    {
        JsonObject root = JsonNode.Parse(WithStrictSchemaV1(
            role == "layout" ? AggregateCollectionManifest() : AggregateRootManifest()))!
            .AsObject();
        JsonObject entry = role switch
        {
            "fixed" => root["types"]![0]!["fixedFields"]![0]!.AsObject(),
            "dynamic" => root["types"]![0]!["dynamicFields"]![0]!.AsObject(),
            "layout" => root["types"]![0]!["dynamicFields"]![0]!["elementLayout"]![0]!
                .AsObject(),
            _ => throw new InvalidOperationException(role),
        };
        entry["referenceContract"] = ReferenceContractJson();

        var dll = StageAggregateCompilerFixture(root.ToJsonString());
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));

        Assert.Contains("non-RID role requires a null referenceContract", error.Message);
    }

    [Fact]
    public void SchemaV1_rid_role_requires_reference_contract_object()
    {
        JsonObject root = JsonNode.Parse(WithStrictSchemaV1(AggregateRootManifest()))!.AsObject();
        JsonObject field = root["types"]![0]!["fixedFields"]![0]!.AsObject();
        field["rustType"] = "u64";
        field["size"] = 8;
        field["align"] = 8;
        field["typeTag"] = 20;

        var dll = StageAggregateCompilerFixture(root.ToJsonString());
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));

        Assert.Contains("RID role requires a referenceContract object", error.Message);
    }

    [Fact]
    public void SchemaV1_reference_type_must_be_factory_eligible()
    {
        JsonObject root = JsonNode.Parse(WithStrictSchemaV1(AggregateRootManifest()))!.AsObject();
        AddReferenceImplementationType(root);
        root["referenceTypes"]![0]!["factoryEligible"] = false;

        var dll = StageAggregateCompilerFixture(root.ToJsonString());
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));

        Assert.Contains("'factoryEligible' must be true", error.Message);
    }

    [Theory]
    [InlineData("root_extra", "unexpected property 'extra'")]
    [InlineData("byte_overflow", "integer from 0 through 255")]
    [InlineData("dot_member", "dot-qualified memberPath segment")]
    [InlineData("duplicate_layout", "duplicate or prefix-conflicting")]
    [InlineData("prefix_layout", "duplicate or prefix-conflicting")]
    [InlineData("nonaggregate_layout", "non-empty elementLayout")]
    [InlineData("aggregate_empty", "elementLayout is empty")]
    [InlineData("reference_key", "direct reference dictionary key tag 17")]
    [InlineData("aggregate_scalar", "scalar kind cannot use aggregate value tag 19")]
    public void SchemaV1_parser_rejects_malformed_role_and_path_metadata(
        string flaw,
        string expected)
    {
        string manifest = MalformedSchemaV1Manifest(flaw);
        var dll = StageAggregateCompilerFixture(manifest);
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(expected, error.Message);
    }

    [Fact]
    public void SchemaV1_parser_accepts_former_names_on_script_fields()
    {
        JsonObject root = JsonNode.Parse(WithStrictSchemaV1(AggregateRootManifest()))!.AsObject();
        JsonObject type = root["types"]![0]!.AsObject();
        type["fixedFields"]![0]!["formerNames"] = new JsonArray("OldFixed");
        type["dynamicFields"]![0]!["formerNames"] = new JsonArray("OldDynamic");
        var dll = StageAggregateCompilerFixture(root.ToJsonString());

        Weaver.Run(new WeaveOptions(dll, ReferencePaths));
    }

    [Fact]
    public void SchemaV1_parser_rejects_reserved_canonical_script_field_path()
    {
        JsonObject root = JsonNode.Parse(WithStrictSchemaV1(AggregateRootManifest()))!.AsObject();
        JsonObject field = root["types"]![0]!["fixedFields"]![0]!.AsObject();
        field["name"] = "__acacia";
        field["memberPath"] = new JsonArray("__acacia");
        var dll = StageAggregateCompilerFixture(root.ToJsonString());

        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("reserved script metadata namespace", error.Message);
        Assert.Contains("__acacia", error.Message);
    }

    [Fact]
    public void SchemaV1_rewritten_control_flow_has_only_valid_long_targets()
    {
        var dll = StageAggregateCompilerFixture(AggregateRootManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(AggregateRootScriptFqn);
        foreach (MethodDefinition method in script.Methods.Where(method => method.HasBody))
        {
            var instructions = new HashSet<Instruction>(method.Body.Instructions);
            Assert.DoesNotContain(method.Body.Instructions, instruction =>
                instruction.OpCode.OperandType == OperandType.ShortInlineBrTarget);
            Assert.All(method.Body.Instructions.Where(instruction =>
                instruction.Operand is Instruction), instruction =>
                Assert.Contains((Instruction)instruction.Operand, instructions));
            Assert.All(method.Body.Instructions.Where(instruction =>
                instruction.Operand is Instruction[]), instruction =>
                Assert.All((Instruction[])instruction.Operand, target =>
                    Assert.Contains(target, instructions)));
        }
    }

    [Fact]
    public void Weaver_rejects_unsupported_manifest_version()
    {
        const int unsupportedVersion = int.MaxValue;
        var dll = StageAggregateCompilerFixture(AggregateRootManifest());
        ReplaceManifestJsonRaw(
            dll,
            $"{{\"schemaVersion\":{unsupportedVersion},\"referenceTypes\":[],\"types\":[]}}");
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(
            $"ECS field manifest: unsupported version {unsupportedVersion}; expected 1.",
            error.Message);
    }

    [Fact]
    public void Mismatched_marked_aggregate_assembly_requires_a_clean_rebuild()
    {
        const int unsupportedVersion = int.MaxValue;
        var dll = StageAggregateCompilerFixture(AggregateRootManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        using (var assembly = AssemblyDefinition.ReadAssembly(
                   dll,
                   new ReaderParameters { InMemory = true }))
        {
            CustomAttribute marker = assembly.CustomAttributes.Single(attribute =>
                attribute.AttributeType.FullName == MarkerPass.MarkerFullName);
            marker.ConstructorArguments[0] = new CustomAttributeArgument(
                marker.ConstructorArguments[0].Type,
                unsupportedVersion);
            WriteSchemaV1FixtureAssembly(assembly, dll);
        }

        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(
            $"{MarkerPass.MarkerFullName}: unsupported version {unsupportedVersion}; expected 1.",
            error.Message);
        Assert.Contains("Rebuild from an unweaved original", error.Message);
    }

    [Theory]
    [InlineData(CollectionFixtureFlaw.DictionaryLdflda, "managed address")]
    [InlineData(CollectionFixtureFlaw.SetLdflda, "managed address")]
    [InlineData(CollectionFixtureFlaw.ConcreteDictionarySink, "concrete Dictionary")]
    [InlineData(CollectionFixtureFlaw.ConcreteProjectionSink, "Keys")]
    [InlineData(CollectionFixtureFlaw.CollectionsMarshal, "CollectionsMarshal")]
    [InlineData(CollectionFixtureFlaw.CustomComparer, "custom comparer")]
    [InlineData(CollectionFixtureFlaw.UnsupportedMember, "no live-view equivalent")]
    [InlineData(CollectionFixtureFlaw.ObjectSink, "concrete Dictionary")]
    [InlineData(CollectionFixtureFlaw.ReferenceEqualsNull, "System.Object::ReferenceEquals")]
    [InlineData(CollectionFixtureFlaw.GetType, "System.Object::GetType")]
    [InlineData(CollectionFixtureFlaw.SetObjectSink, "concrete HashSet")]
    [InlineData(CollectionFixtureFlaw.MixedProjectionProducer, "mixed or non-woven projection producers")]
    [InlineData(CollectionFixtureFlaw.MixedDictionaryEnumeratorProducer, "mixed or non-woven collection producers")]
    [InlineData(CollectionFixtureFlaw.MixedSetEnumeratorProducer, "mixed or non-woven collection producers")]
    [InlineData(CollectionFixtureFlaw.MixedCompoundDictionaryLocal, "concrete Dictionary")]
    [InlineData(CollectionFixtureFlaw.CompoundDictionaryLocalAddress, "concrete Dictionary")]
    public void Tier45_collection_misuse_is_rejected_loudly(
        CollectionFixtureFlaw flaw, string expected)
    {
        var dll = BuildTier45CollectionFixtureAssembly(flaw: flaw);
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(expected, error.Message);
        Assert.Contains(CollectionScriptFqn, error.Message);
    }
}
