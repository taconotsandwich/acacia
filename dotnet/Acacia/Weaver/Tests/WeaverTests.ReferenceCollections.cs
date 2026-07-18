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
    public void SchemaV1_reference_shell_weaves_all_top_level_non_rid_dynamic_roles()
    {
        var dll = StageAggregateCompilerFixture(StatefulReferenceAllDynamicManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition reference = woven.MainModule.GetType(StatefulReferenceImplementationType);
        PropertyDefinition title = Assert.Single(
            reference.Properties,
            property => property.Name == "Title");
        Assert.Equal(
            1,
            CountCalls(title.GetMethod.Body.Instructions, "ReadReferenceObjectDynamicString"));
        Assert.Equal(
            1,
            CountCalls(title.SetMethod.Body.Instructions, "WriteReferenceObjectDynamicString"));

        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method =>
                    method.Name == "<Numbers>k__ReferenceArrayGet").Body.Instructions,
                "ReadReferenceObjectArrayElement"));
        Assert.Equal(
            5,
            reference.Methods.Count(method =>
                method.Name.EndsWith("k__ReferenceListView", StringComparison.Ordinal) &&
                CountCalls(method.Body.Instructions, "CreateReferenceObjectListView") == 1));
        Assert.Equal(
            2,
            reference.Methods.Count(method =>
                method.Name.EndsWith("k__ReferenceDictionaryView", StringComparison.Ordinal) &&
                CountCalls(method.Body.Instructions, "CreateReferenceObjectDictionaryView") == 1));
        Assert.Equal(
            2,
            reference.Methods.Count(method =>
                method.Name.EndsWith("k__ReferenceHashSetView", StringComparison.Ordinal) &&
                CountCalls(method.Body.Instructions, "CreateReferenceObjectHashSetView") == 1));

        foreach (string codecRole in new[]
                 {
                     "AggregateList_element",
                     "AggregateMap_key",
                     "AggregateMap_value",
                     "AggregateSet_element",
                 })
        {
            Assert.Single(reference.Methods, method =>
                method.Name == $"<{codecRole}>k__AggregateEncode");
            Assert.Single(reference.Methods, method =>
                method.Name == $"<{codecRole}>k__AggregateDecode");
        }

        MethodDefinition capture = reference.Methods.Single(method =>
            method.Name == "CaptureAcaciaReferencePayload");
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteDynamicString"));
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteDynamicArray"));
        Assert.Equal(5, CountCalls(capture.Body.Instructions, "WriteDynamicList"));
        Assert.Equal(2, CountCalls(capture.Body.Instructions, "WriteDynamicDictionary"));
        Assert.Equal(2, CountCalls(capture.Body.Instructions, "WriteDynamicSet"));
        Assert.Equal(
            12,
            reference.Methods.Count(method =>
                method.Name.EndsWith("k__ReferenceValueEncode", StringComparison.Ordinal) &&
                CountCalls(method.Body.Instructions, "WriteCollectionValue") == 1));

        MethodDefinition constructor = reference.Methods.Single(method =>
            method.IsConstructor && !method.IsStatic);
        Assert.Equal(
            10,
            constructor.Body.Instructions.Count(instruction =>
                instruction.OpCode == OpCodes.Stfld &&
                instruction.Operand is FieldReference field &&
                field.Name.EndsWith(">k__AcaciaReferenceCollectionScratch", StringComparison.Ordinal)));
        Assert.Contains(constructor.Body.Instructions, instruction =>
            instruction.OpCode == OpCodes.Stfld &&
            (instruction.Operand as FieldReference)?.Name ==
            "<Title>k__AcaciaReferenceScratch");

        MethodDefinition clear = reference.Methods.Single(method =>
            method.Name == "ClearAcaciaReferenceScratch");
        Assert.Equal(22, clear.Body.Instructions.Count(instruction =>
            instruction.OpCode == OpCodes.Initobj));
        Assert.Equal(
            1,
            CountCalls(clear.Body.Instructions, "ClearReferenceObjectCollectionScratch"));
    }

    [Fact]
    public void SchemaV1_non_rid_reference_dynamics_preserve_detached_values_and_capture_wire_roles()
    {
        var dll = StageAggregateCompilerFixture(StatefulReferenceAllDynamicManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        var loadContext = new AssemblyLoadContext(
            "acacia-reference-non-rid-" + Guid.NewGuid().ToString("N"),
            isCollectible: true);
        loadContext.Resolving += (_, name) =>
            name.Name == "Acacia.Engine" ? typeof(Acacia.Engine.AcaciaScript).Assembly : null;
        try
        {
            System.Reflection.Assembly runtimeAssembly = loadContext.LoadFromAssemblyPath(dll);
            Type referenceType = runtimeAssembly.GetType(
                StatefulReferenceImplementationType,
                throwOnError: true)!;
            Type keyType = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.ReferenceMapKey",
                throwOnError: true)!;
            object root = Activator.CreateInstance(referenceType)!;

            Assert.Equal("seed", referenceType.GetMethod("ReadTitle")!.Invoke(root, null));
            referenceType.GetMethod("WriteTitle")!.Invoke(root, new object?[] { "woven" });
            Assert.Equal("woven", referenceType.GetMethod("ReadTitle")!.Invoke(root, null));
            Assert.Equal(2, referenceType.GetMethod("NumberCount")!.Invoke(root, null));
            referenceType.GetMethod("WriteNumber")!.Invoke(root, new object[] { 1, 6 });
            Assert.Equal(6, referenceType.GetMethod("ReadNumber")!.Invoke(root, new object[] { 1 }));
            referenceType.GetMethod("WriteNumbers")!.Invoke(
                root,
                new object[] { new[] { 9, 10 } });
            referenceType.GetMethod("AddWord")!.Invoke(root, new object[] { "two" });
            Assert.Equal(2, referenceType.GetMethod("WordCount")!.Invoke(root, null));
            Assert.Equal(1, referenceType.GetMethod("AssetCount")!.Invoke(root, null));
            Assert.Equal(1, referenceType.GetMethod("NodeCount")!.Invoke(root, null));
            Assert.Equal(1, referenceType.GetMethod("ComponentCount")!.Invoke(root, null));

            object aggregateSeven = Activator.CreateInstance(keyType)!;
            keyType.GetField("Id")!.SetValue(aggregateSeven, 7);
            referenceType.GetMethod("AddAggregate")!.Invoke(root, new[] { aggregateSeven });
            object readAggregate = referenceType.GetMethod("ReadAggregate")!.Invoke(
                root,
                new object[] { 1 })!;
            Assert.Equal(7, keyType.GetField("Id")!.GetValue(readAggregate));
            referenceType.GetMethod("WriteScore")!.Invoke(
                root,
                new object[] { "extra", 12 });
            Assert.Equal(
                12,
                referenceType.GetMethod("ReadScore")!.Invoke(
                    root,
                    new object[] { "extra" }));

            object aggregateFour = Activator.CreateInstance(keyType)!;
            keyType.GetField("Id")!.SetValue(aggregateFour, 4);
            object aggregateNine = Activator.CreateInstance(keyType)!;
            keyType.GetField("Id")!.SetValue(aggregateNine, 9);
            referenceType.GetMethod("WriteAggregateMap")!.Invoke(
                root,
                new[] { aggregateSeven, aggregateNine });
            object mapValue = referenceType.GetMethod("ReadAggregateMap")!.Invoke(
                root,
                new[] { aggregateSeven })!;
            Assert.Equal(9, keyType.GetField("Id")!.GetValue(mapValue));
            Assert.False((bool)referenceType.GetMethod("AddWeight")!.Invoke(
                root,
                new object[] { 0.0f })!);
            Assert.True((bool)referenceType.GetMethod("ContainsWeight")!.Invoke(
                root,
                new object[] { -0.0f })!);
            Assert.True((bool)referenceType.GetMethod("AddAggregateSet")!.Invoke(
                root,
                new[] { aggregateSeven })!);
            Assert.False((bool)referenceType.GetMethod("AddAggregateSet")!.Invoke(
                root,
                new[] { aggregateSeven })!);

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
            Assert.Single(nodes.Cast<object>());
            object rootNode = nodes.GetValue(0)!;
            Dictionary<string, byte[]> payloads = CapturedDynamicPayloads(rootNode);
            Assert.Equal(11, payloads.Count);
            Assert.Equal(5, BitConverter.ToInt32(payloads["Title"], 0));
            Assert.Equal(2, BitConverter.ToInt32(payloads["Numbers"], 0));
            Assert.Equal(9, BitConverter.ToInt32(payloads["Numbers"], sizeof(int)));
            Assert.Equal(2, BitConverter.ToInt32(payloads["Words"], 0));
            Assert.Equal(1, BitConverter.ToInt32(payloads["Assets"], 0));
            Assert.Equal(1, BitConverter.ToInt32(payloads["Nodes"], 0));
            Assert.Equal(1, BitConverter.ToInt32(payloads["Components"], 0));
            Assert.Equal(2, BitConverter.ToInt32(payloads["AggregateList"], 0));
            Assert.Equal(2, BitConverter.ToInt32(payloads["Scores"], 0));
            Assert.Equal(2, BitConverter.ToInt32(payloads["AggregateMap"], 0));
            Assert.Equal(2, BitConverter.ToInt32(payloads["Weights"], 0));
            Assert.Equal(2, BitConverter.ToInt32(payloads["AggregateSet"], 0));

            Acacia.Engine.IAcaciaReferenceObject attached =
                (Acacia.Engine.IAcaciaReferenceObject)root;
            attached.BindAcaciaReference(1, 2, 3, 4, 5);
            attached.ClearAcaciaReferenceScratch();
            foreach (string memberName in new[]
                     {
                         "Numbers",
                         "Words",
                         "Assets",
                         "Nodes",
                         "Components",
                         "AggregateList",
                         "Scores",
                         "AggregateMap",
                         "Weights",
                         "AggregateSet",
                     })
            {
                Assert.Null(referenceType.GetField(
                    $"<{memberName}>k__AcaciaReferenceCollectionScratch",
                    System.Reflection.BindingFlags.Instance |
                    System.Reflection.BindingFlags.Public |
                    System.Reflection.BindingFlags.NonPublic)!.GetValue(root));
            }
            Assert.Null(referenceType.GetField(
                "<Title>k__AcaciaReferenceScratch",
                System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.Public |
                System.Reflection.BindingFlags.NonPublic)!.GetValue(root));
        }
        finally
        {
            loadContext.Unload();
        }
    }

    [Fact]
    public void SchemaV1_reference_object_nested_aggregate_uses_one_atomic_graph_batch()
    {
        var dll = StageAggregateCompilerFixture(
            StatefulNestedReferenceAggregateManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition reference = woven.MainModule.GetType(
            StatefulReferenceImplementationType);
        Assert.Contains(
            reference.Fields,
            field => field.Name ==
                "<Nested>k__AcaciaReferenceAggregateScratch");
        MethodDefinition setter = reference.Methods.Single(
            method => method.Name == "set_Nested");
        Assert.Equal(
            1,
            CountCalls(setter.Body.Instructions, "BeginReferenceObjectAggregateWrite"));
        Assert.Equal(
            1,
            CountCalls(setter.Body.Instructions, "CommitReferenceObjectAggregateWrite"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "StageSerializedReference"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "StageArrayReferenceAggregate"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "StageListReferenceAggregate"));
        Assert.Equal(
            1,
            CountCalls(setter.Body.Instructions, "StageDictionaryReferenceAggregate"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "StageHashSetReferenceAggregate"));
        MethodDefinition capture = reference.Methods.Single(
            method => method.Name.Contains("CaptureReferenceAggregate", StringComparison.Ordinal));
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteFixedReference"));
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteDynamicArray"));
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteDynamicList"));
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteDynamicDictionary"));
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteDynamicSet"));
        Assert.NotNull(Weaver.Inspect(dll));
    }

    [Fact]
    public void SchemaV1_reference_object_nested_aggregate_preserves_detached_graph_and_clear_guards()
    {
        var dll = StageAggregateCompilerFixture(
            StatefulNestedReferenceAggregateManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        var loadContext = new AssemblyLoadContext(
            "acacia-reference-nested-aggregate-" + Guid.NewGuid().ToString("N"),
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
            Type aggregateType = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.ReferenceAggregateCollections",
                throwOnError: true)!;
            Type holderType = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.ReferenceHolder",
                throwOnError: true)!;
            Type contractType = runtimeAssembly.GetType(
                ReferenceContractType,
                throwOnError: true)!;
            object root = Activator.CreateInstance(referenceType)!;
            object child = Activator.CreateInstance(referenceType)!;
            referenceType.GetMethod("WriteNext")!.Invoke(child, new[] { root });

            object childHolder = Activator.CreateInstance(holderType)!;
            holderType.GetField("Nested")!.SetValue(childHolder, child);
            object rootHolder = Activator.CreateInstance(holderType)!;
            holderType.GetField("Nested")!.SetValue(rootHolder, root);
            object nested = Activator.CreateInstance(aggregateType)!;
            aggregateType.GetField("Count")!.SetValue(nested, 21);
            aggregateType.GetField("Fixed")!.SetValue(nested, childHolder);
            Array array = Array.CreateInstance(holderType, 2);
            array.SetValue(childHolder, 0);
            array.SetValue(rootHolder, 1);
            aggregateType.GetField("Array")!.SetValue(nested, array);

            Type listType = typeof(List<>).MakeGenericType(holderType);
            object list = Activator.CreateInstance(listType)!;
            listType.GetMethod("Add")!.Invoke(list, new[] { childHolder });
            aggregateType.GetField("List")!.SetValue(nested, list);
            Type dictionaryType = typeof(Dictionary<,>).MakeGenericType(
                typeof(string), holderType);
            object dictionary = Activator.CreateInstance(dictionaryType)!;
            dictionaryType.GetMethod("Add")!.Invoke(
                dictionary,
                new object[] { "child", childHolder });
            aggregateType.GetField("Dictionary")!.SetValue(nested, dictionary);
            Type setType = typeof(HashSet<>).MakeGenericType(holderType);
            object set = Activator.CreateInstance(setType)!;
            Assert.True((bool)setType.GetMethod("Add")!.Invoke(set, new[] { childHolder })!);
            aggregateType.GetField("Set")!.SetValue(nested, set);

            referenceType.GetMethod("WriteNestedWhole")!.Invoke(root, new[] { nested });
            Assert.Equal(21, referenceType.GetMethod("ReadNestedCount")!.Invoke(root, null));
            Assert.Same(child, referenceType.GetMethod("ReadNestedFixed")!.Invoke(root, null));
            referenceType.GetMethod("WriteNestedCount")!.Invoke(root, new object[] { 22 });
            Assert.Equal(22, referenceType.GetMethod("ReadNestedCount")!.Invoke(root, null));
            referenceType.GetMethod("AddNestedList")!.Invoke(root, new[] { childHolder });
            Assert.False((bool)referenceType.GetMethod("AddNestedSet")!.Invoke(
                root,
                new[] { childHolder })!);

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
            byte[] fixedBlob = (byte[])rootNode.GetType()
                .GetProperty("FixedBlob")!.GetValue(rootNode)!;
            Assert.Equal(2UL, BitConverter.ToUInt64(fixedBlob, 24));
            Dictionary<string, byte[]> payloads = CapturedDynamicPayloads(rootNode);
            Assert.Equal(2, BitConverter.ToInt32(payloads["Nested.Array"], 0));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["Nested.Array"], 8));
            Assert.Equal(1UL, BitConverter.ToUInt64(payloads["Nested.Array"], 20));
            Assert.Equal(2, BitConverter.ToInt32(payloads["Nested.List"], 0));
            Assert.Equal(1, BitConverter.ToInt32(payloads["Nested.Dictionary"], 0));
            Assert.Equal(1, BitConverter.ToInt32(payloads["Nested.Set"], 0));

            Acacia.Engine.IAcaciaReferenceObject attached =
                (Acacia.Engine.IAcaciaReferenceObject)root;
            attached.BindAcaciaReference(1, 2, 3, 4, 5);
            attached.ClearAcaciaReferenceScratch();
            object cleared = referenceType.GetField(
                "<Nested>k__AcaciaReferenceAggregateScratch",
                System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.Public |
                System.Reflection.BindingFlags.NonPublic)!.GetValue(root)!;
            Assert.Equal(0, aggregateType.GetField("Count")!.GetValue(cleared));
            Assert.Null(aggregateType.GetField("List")!.GetValue(cleared));
            attached.InvalidateAcaciaReference(1, 2, 3, 4, 5);
            System.Reflection.TargetInvocationException collectedRead = Assert.Throws<
                System.Reflection.TargetInvocationException>(() =>
                referenceType.GetMethod("ReadNestedCount")!.Invoke(root, null));
            Assert.IsType<InvalidOperationException>(collectedRead.InnerException);
            Assert.Equal(
                Acacia.Engine.ReferenceAttachmentState.Collected,
                attached.AcaciaReferenceAttachment.State);
            Assert.True(contractType.IsAssignableFrom(referenceType));
        }
        finally
        {
            loadContext.Unload();
        }
    }

    [Fact]
    public void SchemaV1_reference_array_rejects_managed_element_addresses_before_weaving()
    {
        var dll = StageAggregateCompilerFixture(AddressReferenceArrayManifest());
        WeaverException error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(
            "managed references to reference-type array elements are not ECS-stable",
            error.Message,
            StringComparison.Ordinal);
        Assert.Contains("ElementReference", error.Message, StringComparison.Ordinal);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void SchemaV1_reference_contract_rejects_unassignable_shipped_implementation()
    {
        JsonObject root = JsonNode.Parse(WithStrictSchemaV1(AggregateRootManifest()))!.AsObject();
        AddReferenceImplementationType(root, UnrelatedReferenceImplementationType);
        JsonObject field = root["types"]![0]!["fixedFields"]![0]!.AsObject();
        field["rustType"] = "u64";
        field["size"] = 8;
        field["align"] = 8;
        field["typeTag"] = 20;
        field["defaultValue"] = null;
        field["referenceContract"] = ReferenceContractJson(UnrelatedReferenceImplementationType);

        var dll = StageAggregateCompilerFixture(root.ToJsonString());
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));

        Assert.Contains(UnrelatedReferenceImplementationType, error.Message);
        Assert.Contains("not assignable", error.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void SchemaV1_reference_contract_rejects_user_authored_attachment_interface()
    {
        JsonObject root = JsonNode.Parse(WithStrictSchemaV1(AggregateRootManifest()))!.AsObject();
        AddReferenceImplementationType(root, ForgedReferenceImplementationType);
        JsonObject field = root["types"]![0]!["fixedFields"]![0]!.AsObject();
        field["rustType"] = "u64";
        field["size"] = 8;
        field["align"] = 8;
        field["typeTag"] = 20;
        field["defaultValue"] = null;
        field["referenceContract"] = ReferenceContractJson(ForgedReferenceImplementationType);

        var dll = StageAggregateCompilerFixture(root.ToJsonString());
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));

        Assert.Contains(ForgedReferenceImplementationType, error.Message);
        Assert.Contains("Weaver-owned", error.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void SchemaV1_direct_reference_array_uses_atomic_reference_backend()
    {
        var dll = StageAggregateCompilerFixture(
            DynamicReferenceManifest(false, "Payloads", 1));
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(ReferenceScriptType);
        Assert.DoesNotContain(script.Fields, field => field.Name == "Payloads");
        MethodDefinition getter = script.Methods.Single(
            method => method.Name == "<Payloads>k__ArrayGet");
        MethodDefinition setter = script.Methods.Single(
            method => method.Name == "<Payloads>k__ArraySet");
        MethodDefinition length = script.Methods.Single(
            method => method.Name == "<Payloads>k__ArrayLen");
        MethodDefinition setAll = script.Methods.Single(
            method => method.Name == "<Payloads>k__ArraySetAll");
        Assert.Equal(
            1,
            CountCalls(getter.Body.Instructions, "ReadSerializedReferenceArrayElement"));
        Assert.Equal(
            1,
            CountCalls(setter.Body.Instructions, "WriteSerializedReferenceArrayElement"));
        Assert.Equal(1, CountCalls(length.Body.Instructions, "ReadArrayLength"));
        Assert.Equal(
            1,
            CountCalls(setAll.Body.Instructions, "WriteWholeSerializedReferenceArray"));
    }

    [Theory]
    [InlineData(
        "PayloadList",
        2,
        "<PayloadList>k__ListShim",
        "CreateSerializedReferenceListShim",
        "<PayloadList>k__ListSetAll",
        "WriteWholeSerializedReferenceList")]
    [InlineData(
        "PayloadMap",
        3,
        "<PayloadMap>k__DictionaryShim",
        "CreateSerializedReferenceDictionaryValueShim",
        "<PayloadMap>k__DictionarySetAll",
        "WriteWholeSerializedReferenceDictionary")]
    [InlineData(
        "PayloadSet",
        4,
        "<PayloadSet>k__HashSetShim",
        "CreateSerializedReferenceHashSetShim",
        "<PayloadSet>k__HashSetSetAll",
        "WriteWholeSerializedReferenceHashSet")]
    public void SchemaV1_direct_reference_collection_uses_atomic_reference_backend(
        string fieldName,
        int kind,
        string shimMethodName,
        string shimFactoryName,
        string setAllMethodName,
        string setAllHelperName)
    {
        var dll = StageAggregateCompilerFixture(
            DynamicReferenceManifest(false, fieldName, kind));
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(ReferenceScriptType);
        Assert.DoesNotContain(script.Fields, field => field.Name == fieldName);
        MethodDefinition shim = script.Methods.Single(method => method.Name == shimMethodName);
        MethodDefinition setAll = script.Methods.Single(method => method.Name == setAllMethodName);
        Assert.Equal(1, CountCalls(shim.Body.Instructions, shimFactoryName));
        Assert.Equal(1, CountCalls(setAll.Body.Instructions, setAllHelperName));
    }
}
