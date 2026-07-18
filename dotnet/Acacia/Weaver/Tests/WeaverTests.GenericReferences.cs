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
    public void SchemaV1_closed_generic_reference_layouts_dispatch_per_construction()
    {
        string manifest = WithCanonicalScriptTypeId(
            GenericClosedReferenceManifest(),
            ReferenceScriptType);
        var dll = StageAggregateCompilerFixture(manifest);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        ShippedAssemblyMetadata shipped = ShippedMetadataCompiler.Extract(dll);
        ShippedMetadataTypeFingerprint[] genericFingerprints = shipped.TypeFingerprints
            .Where(type => type.FullName.StartsWith(
                "Acacia.Weaver.TestFixtures.GenericReferencePayload<",
                StringComparison.Ordinal))
            .ToArray();
        Assert.Equal(2, genericFingerprints.Length);
        Assert.Equal(2, genericFingerprints.Select(type => type.TypeId).Distinct().Count());
        Assert.Equal(2, genericFingerprints.Select(type => type.LayoutFingerprint).Distinct().Count());

        using (var woven = AssemblyDefinition.ReadAssembly(dll))
        {
            TypeDefinition generic = woven.MainModule.GetType(
                "Acacia.Weaver.TestFixtures.GenericReferencePayload`1");
            Assert.Single(generic.Fields, field =>
                field.Name == "<AcaciaReferenceAttachment>k__AcaciaWeaver");
            Assert.Single(generic.Methods, method =>
                method.Name == "CaptureAcaciaReferencePayload");
            PropertyDefinition value = Assert.Single(
                generic.Properties,
                property => property.Name == "Value");
            Assert.Equal(
                2,
                CountCalls(value.GetMethod.Body.Instructions, "ReadFixedValueBoxed"));
            PropertyDefinition tail = Assert.Single(
                generic.Properties,
                property => property.Name == "Tail");
            Assert.Equal(
                2,
                CountCalls(tail.GetMethod.Body.Instructions, "ReadFixedValue"));
            Assert.True(HasLdcI4(tail.GetMethod.Body.Instructions, 4));
            Assert.True(HasLdcI4(tail.GetMethod.Body.Instructions, 8));
        }

        var loadContext = new AssemblyLoadContext(
            "acacia-generic-reference-" + Guid.NewGuid().ToString("N"),
            isCollectible: true);
        loadContext.Resolving += (_, name) =>
            name.Name == "Acacia.Engine" ? typeof(Acacia.Engine.AcaciaScript).Assembly : null;
        try
        {
            System.Reflection.Assembly runtimeAssembly = loadContext.LoadFromAssemblyPath(dll);
            Type open = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.GenericReferencePayload`1",
                throwOnError: true)!;
            AssertGenericCapture(open.MakeGenericType(typeof(int)), 41, 17, 8, 4);
            AssertGenericCapture(open.MakeGenericType(typeof(long)), 43L, 19, 16, 8);
        }
        finally
        {
            loadContext.Unload();
        }

        static void AssertGenericCapture(
            Type type,
            object value,
            int tail,
            int expectedBlobLength,
            int tailOffset)
        {
            object instance = Activator.CreateInstance(type)!;
            type.GetMethod("WriteValue")!.Invoke(instance, new[] { value });
            type.GetMethod("WriteTail")!.Invoke(instance, new object[] { tail });
            Assert.Equal(value, type.GetMethod("ReadValue")!.Invoke(instance, null));
            Assert.Equal(tail, type.GetMethod("ReadTail")!.Invoke(instance, null));

            object captured = CaptureReferenceGraph(instance);
            Array nodes = (Array)captured.GetType().GetProperty("Nodes")!.GetValue(captured)!;
            object node = Assert.Single(nodes.Cast<object>());
            byte[] fixedBlob = (byte[])node.GetType().GetProperty("FixedBlob")!.GetValue(node)!;
            Assert.Equal(expectedBlobLength, fixedBlob.Length);
            if (value is int intValue)
                Assert.Equal(intValue, BitConverter.ToInt32(fixedBlob, 0));
            else
                Assert.Equal((long)value, BitConverter.ToInt64(fixedBlob, 0));
            Assert.Equal(tail, BitConverter.ToInt32(fixedBlob, tailOffset));

            var attached = (Acacia.Engine.IAcaciaReferenceObject)instance;
            attached.BindAcaciaReference(1, 2, 3, 4, 5);
            attached.ClearAcaciaReferenceScratch();
            Assert.Equal(Activator.CreateInstance(type.GetGenericArguments()[0]),
                type.GetField(
                    "<Value>k__AcaciaReferenceScratch",
                    System.Reflection.BindingFlags.Instance |
                    System.Reflection.BindingFlags.Public |
                    System.Reflection.BindingFlags.NonPublic)!.GetValue(instance));
            Assert.Equal(0, type.GetField(
                "<Tail>k__AcaciaReferenceScratch",
                System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.Public |
                System.Reflection.BindingFlags.NonPublic)!.GetValue(instance));
            attached.InvalidateAcaciaReference(1, 2, 3, 4, 5);
        }
    }

    [Fact]
    public void SchemaV1_nested_closed_generic_reference_with_constructed_argument_is_woven()
    {
        string manifest = WithCanonicalScriptTypeId(
            NestedGenericReferenceManifest(),
            ReferenceScriptType);
        var dll = StageAggregateCompilerFixture(manifest);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        ShippedAssemblyMetadata shipped = ShippedMetadataCompiler.Extract(dll);
        ShippedMetadataTypeFingerprint nestedFingerprint = Assert.Single(
            shipped.TypeFingerprints,
            type => type.FullName.StartsWith(
                "Acacia.Weaver.TestFixtures.GenericReferenceContainer<",
                StringComparison.Ordinal));
        Assert.NotEqual(0UL, nestedFingerprint.TypeId);
        Assert.NotEqual(0UL, nestedFingerprint.LayoutFingerprint);

        using (var woven = AssemblyDefinition.ReadAssembly(dll))
        {
            TypeDefinition nested = woven.MainModule.GetTypes().Single(type =>
                type.Name == "Payload`1" &&
                type.DeclaringType?.Name == "GenericReferenceContainer`1");
            Assert.Single(nested.Fields, field =>
                field.Name == "<AcaciaReferenceAttachment>k__AcaciaWeaver");
            Assert.Single(nested.Properties, property => property.Name == "Count");
            Assert.Single(nested.Methods, method =>
                method.Name == "CaptureAcaciaReferencePayload");
        }

        var loadContext = new AssemblyLoadContext(
            "acacia-nested-generic-reference-" + Guid.NewGuid().ToString("N"),
            isCollectible: true);
        loadContext.Resolving += (_, name) =>
            name.Name == "Acacia.Engine" ? typeof(Acacia.Engine.AcaciaScript).Assembly : null;
        try
        {
            System.Reflection.Assembly runtimeAssembly = loadContext.LoadFromAssemblyPath(dll);
            Type nestedOpen = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.GenericReferenceContainer`1+Payload`1",
                throwOnError: true)!;
            Type genericArgument = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.GenericReferencePayload`1",
                throwOnError: true)!.MakeGenericType(typeof(long));
            Type nestedClosed = nestedOpen.MakeGenericType(typeof(int), genericArgument);
            object instance = Activator.CreateInstance(nestedClosed)!;
            object captured = CaptureReferenceGraph(instance);
            Array nodes = (Array)captured.GetType().GetProperty("Nodes")!.GetValue(captured)!;
            object node = Assert.Single(nodes.Cast<object>());
            byte[] fixedBlob = (byte[])node.GetType().GetProperty("FixedBlob")!.GetValue(node)!;
            Assert.Equal(23, BitConverter.ToInt32(fixedBlob, 0));
        }
        finally
        {
            loadContext.Unload();
        }
    }

    [Fact]
    public void SchemaV1_inherited_reference_state_is_woven_once_and_dispatched_per_concrete_layout()
    {
        var dll = StageAggregateCompilerFixture(InheritedReferenceManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using (var woven = AssemblyDefinition.ReadAssembly(dll))
        {
            TypeDefinition abstractBase = woven.MainModule.GetType(
                "Acacia.Weaver.TestFixtures.InheritedReferenceBase");
            TypeDefinition typeA = woven.MainModule.GetType(
                "Acacia.Weaver.TestFixtures.InheritedReferenceA");
            TypeDefinition typeB = woven.MainModule.GetType(
                "Acacia.Weaver.TestFixtures.InheritedReferenceB");
            Assert.Single(abstractBase.Fields, field =>
                field.Name == "<AcaciaReferenceAttachment>k__AcaciaWeaver");
            Assert.DoesNotContain(typeA.Fields, field =>
                field.Name == "<AcaciaReferenceAttachment>k__AcaciaWeaver");
            Assert.DoesNotContain(typeB.Fields, field =>
                field.Name == "<AcaciaReferenceAttachment>k__AcaciaWeaver");
            Assert.Single(abstractBase.Properties, property => property.Name == "BaseCount");
            Assert.Single(abstractBase.Properties, property => property.Name == "BaseTitle");
            Assert.Single(abstractBase.Properties, property => property.Name == "BaseHolder");
            Assert.DoesNotContain(typeA.Properties, property => property.Name == "BaseCount");
            Assert.DoesNotContain(typeB.Properties, property => property.Name == "BaseCount");
            MethodDefinition capture = Assert.Single(abstractBase.Methods, method =>
                method.Name == "CaptureAcaciaReferencePayload");
            Assert.Equal(
                2,
                capture.Body.Instructions.Count(instruction =>
                    instruction.OpCode == OpCodes.Call &&
                    instruction.Operand is MethodReference target &&
                    target.Name.StartsWith("<Capture_", StringComparison.Ordinal)));

            TypeDefinition concreteBase = woven.MainModule.GetType(
                "Acacia.Weaver.TestFixtures.ConcreteInheritedReferenceBase");
            TypeDefinition concreteDerived = woven.MainModule.GetType(
                "Acacia.Weaver.TestFixtures.ConcreteInheritedReferenceDerived");
            Assert.Single(concreteBase.Fields, field =>
                field.Name == "<AcaciaReferenceAttachment>k__AcaciaWeaver");
            Assert.DoesNotContain(concreteDerived.Fields, field =>
                field.Name == "<AcaciaReferenceAttachment>k__AcaciaWeaver");
            Assert.Single(concreteBase.Properties, property => property.Name == "SharedCount");
            Assert.DoesNotContain(concreteDerived.Properties, property =>
                property.Name == "SharedCount");
        }

        var loadContext = new AssemblyLoadContext(
            "acacia-inherited-reference-" + Guid.NewGuid().ToString("N"),
            isCollectible: true);
        loadContext.Resolving += (_, name) =>
            name.Name == "Acacia.Engine" ? typeof(Acacia.Engine.AcaciaScript).Assembly : null;
        try
        {
            System.Reflection.Assembly runtimeAssembly = loadContext.LoadFromAssemblyPath(dll);
            Type typeA = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.InheritedReferenceA",
                throwOnError: true)!;
            Type typeB = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.InheritedReferenceB",
                throwOnError: true)!;
            object root = Activator.CreateInstance(typeA)!;
            object child = Activator.CreateInstance(typeB)!;
            typeA.GetMethod("WriteBaseCount")!.Invoke(root, new object[] { 31 });
            typeA.GetMethod("WriteBaseTitle")!.Invoke(root, new object?[] { "root" });
            typeA.GetMethod("AddBaseLink")!.Invoke(root, new[] { child });
            typeA.GetMethod("AddBaseLink")!.Invoke(root, new[] { root });
            typeA.GetMethod("WriteBaseNested")!.Invoke(root, new[] { child });
            Assert.Equal(31, typeA.GetMethod("ReadBaseCount")!.Invoke(root, null));
            Assert.Equal("root", typeA.GetMethod("ReadBaseTitle")!.Invoke(root, null));
            Assert.Same(child, typeA.GetMethod("ReadBaseNested")!.Invoke(root, null));
            Assert.Same(root, typeA.GetMethod("ReadBaseLink")!.Invoke(root, new object[] { 1 }));

            object captured = CaptureReferenceGraph(root);
            Array nodes = (Array)captured.GetType().GetProperty("Nodes")!.GetValue(captured)!;
            Assert.Equal(2, nodes.Length);
            object rootNode = nodes.GetValue(0)!;
            byte[] fixedBlob = (byte[])rootNode.GetType()
                .GetProperty("FixedBlob")!.GetValue(rootNode)!;
            Assert.Equal(24, fixedBlob.Length);
            Assert.Equal(31, BitConverter.ToInt32(fixedBlob, 0));
            Assert.Equal(2UL, BitConverter.ToUInt64(fixedBlob, 8));
            Assert.Equal(5, BitConverter.ToInt32(fixedBlob, 16));
            Dictionary<string, byte[]> payloads = CapturedDynamicPayloads(rootNode);
            Assert.Equal(2, BitConverter.ToInt32(payloads["BaseLinks"], 0));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["BaseLinks"], 4));
            Assert.Equal(1UL, BitConverter.ToUInt64(payloads["BaseLinks"], 12));
            Assert.Contains("BaseTitle", payloads.Keys);

            var attached = (Acacia.Engine.IAcaciaReferenceObject)root;
            attached.BindAcaciaReference(1, 2, 3, 4, 5);
            attached.ClearAcaciaReferenceScratch();
            Type inheritedBase = typeA.BaseType!;
            Assert.Equal(0, inheritedBase.GetField(
                "<BaseCount>k__AcaciaReferenceScratch",
                System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.NonPublic)!.GetValue(root));
            Assert.Null(inheritedBase.GetField(
                "<BaseTitle>k__AcaciaReferenceScratch",
                System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.NonPublic)!.GetValue(root));
            Assert.Null(inheritedBase.GetField(
                "<BaseLinks>k__AcaciaReferenceCollectionScratch",
                System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.NonPublic)!.GetValue(root));
            attached.InvalidateAcaciaReference(1, 2, 3, 4, 5);

            Type concreteBase = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.ConcreteInheritedReferenceBase",
                throwOnError: true)!;
            Type concreteDerived = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.ConcreteInheritedReferenceDerived",
                throwOnError: true)!;
            object baseObject = Activator.CreateInstance(concreteBase)!;
            object derivedObject = Activator.CreateInstance(concreteDerived)!;
            concreteBase.GetMethod("WriteSharedCount")!.Invoke(baseObject, new object[] { 47 });
            concreteDerived.GetMethod("WriteSharedCount")!.Invoke(derivedObject, new object[] { 53 });
            byte[] baseBlob = CapturedFixedBlob(baseObject);
            byte[] derivedBlob = CapturedFixedBlob(derivedObject);
            Assert.Equal(4, baseBlob.Length);
            Assert.Equal(47, BitConverter.ToInt32(baseBlob, 0));
            Assert.Equal(16, derivedBlob.Length);
            Assert.Equal(53, BitConverter.ToInt32(derivedBlob, 0));
            Assert.Equal(13L, BitConverter.ToInt64(derivedBlob, 8));
        }
        finally
        {
            loadContext.Unload();
        }

        static byte[] CapturedFixedBlob(object value)
        {
            object captured = CaptureReferenceGraph(value);
            Array nodes = (Array)captured.GetType().GetProperty("Nodes")!.GetValue(captured)!;
            object node = Assert.Single(nodes.Cast<object>());
            return (byte[])node.GetType().GetProperty("FixedBlob")!.GetValue(node)!;
        }
    }

    [Fact]
    public void SchemaV1_reference_shell_weaves_direct_rid_collection_views_and_capture()
    {
        var dll = StageAggregateCompilerFixture(StatefulReferenceCollectionManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition reference = woven.MainModule.GetType(StatefulReferenceImplementationType);
        string[] memberNames = { "Links", "Items", "Unique", "Named", "ByKey" };
        foreach (string memberName in memberNames)
        {
            Assert.DoesNotContain(reference.Fields, field => field.Name == memberName);
            FieldDefinition scratch = Assert.Single(reference.Fields, field =>
                field.Name == $"<{memberName}>k__AcaciaReferenceCollectionScratch");
            Assert.True(scratch.IsNotSerialized);
        }

        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method =>
                    method.Name == "<Links>k__ReferenceArrayGet").Body.Instructions,
                "ReadReferenceObjectArrayElement"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method =>
                    method.Name == "<Links>k__ReferenceArraySet").Body.Instructions,
                "WriteReferenceObjectArrayElement"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method =>
                    method.Name == "<Links>k__ReferenceArrayLength").Body.Instructions,
                "ReadReferenceObjectArrayLength"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method =>
                    method.Name == "<Links>k__ReferenceArraySetAll").Body.Instructions,
                "WriteWholeReferenceObjectArray"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method => method.Name == "ReadLink").Body.Instructions,
                "<Links>k__ReferenceArrayGet"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method => method.Name == "WriteLink").Body.Instructions,
                "<Links>k__ReferenceArraySet"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method => method.Name == "LinkCount").Body.Instructions,
                "<Links>k__ReferenceArrayLength"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method => method.Name == "WriteLinks").Body.Instructions,
                "<Links>k__ReferenceArraySetAll"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method =>
                    method.Name == "<Items>k__ReferenceListView").Body.Instructions,
                "CreateReferenceObjectListView"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method =>
                    method.Name == "<Named>k__ReferenceDictionaryView").Body.Instructions,
                "CreateReferenceObjectDictionaryView"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method =>
                    method.Name == "<Unique>k__ReferenceHashSetView").Body.Instructions,
                "CreateReferenceObjectHashSetView"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method =>
                    method.Name == "<Items>k__ReferenceListSetAll")
                    .Body.Instructions,
                "WriteReferenceObjectListView"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method =>
                    method.Name == "<Named>k__ReferenceDictionarySetAll")
                    .Body.Instructions,
                "WriteReferenceObjectDictionaryView"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method =>
                    method.Name == "<Unique>k__ReferenceHashSetSetAll")
                    .Body.Instructions,
                "WriteReferenceObjectHashSetView"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method => method.Name == "WriteItems")
                    .Body.Instructions,
                "<Items>k__ReferenceListSetAll"));

        MethodDefinition constructor = reference.Methods.Single(method =>
            method.IsConstructor && !method.IsStatic);
        Assert.Equal(5, constructor.Body.Instructions.Count(instruction =>
            instruction.OpCode == OpCodes.Stfld &&
            instruction.Operand is FieldReference field &&
            field.Name.EndsWith(">k__AcaciaReferenceCollectionScratch", StringComparison.Ordinal)));

        MethodDefinition capture = reference.Methods.Single(method =>
            method.Name == "CaptureAcaciaReferencePayload");
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteDynamicArray"));
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteDynamicList"));
        Assert.Equal(2, CountCalls(capture.Body.Instructions, "WriteDynamicDictionary"));
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteDynamicSet"));
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "GetDetachedReferenceObjectList"));
        Assert.Equal(
            2,
            CountCalls(capture.Body.Instructions, "GetDetachedReferenceObjectDictionary"));
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "GetDetachedReferenceObjectHashSet"));

        MethodDefinition aggregateKeyEncoder = reference.Methods.Single(method =>
            method.Name == "<ByKey>k__ReferenceValueEncode");
        Assert.Equal(
            1,
            CountCalls(aggregateKeyEncoder.Body.Instructions, "WriteCollectionValue"));
        Assert.Single(reference.Methods, method =>
            method.Name == "<ByKey_key>k__AggregateEncode");
        Assert.Single(reference.Methods, method =>
            method.Name == "<ByKey_key>k__AggregateDecode");

        MethodDefinition clear = reference.Methods.Single(method =>
            method.Name == "ClearAcaciaReferenceScratch");
        Assert.Equal(11, clear.Body.Instructions.Count(instruction =>
            instruction.OpCode == OpCodes.Initobj));
        Assert.Equal(
            1,
            CountCalls(clear.Body.Instructions, "ClearReferenceObjectCollectionScratch"));
    }

    [Fact]
    public void SchemaV1_reference_collection_views_preserve_detached_behavior_and_graph_rids()
    {
        var dll = StageAggregateCompilerFixture(StatefulReferenceCollectionManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        var loadContext = new AssemblyLoadContext(
            "acacia-reference-collections-" + Guid.NewGuid().ToString("N"),
            isCollectible: true);
        loadContext.Resolving += (_, name) =>
            name.Name == "Acacia.Engine" ? typeof(Acacia.Engine.AcaciaScript).Assembly : null;
        try
        {
            System.Reflection.Assembly runtimeAssembly = loadContext.LoadFromAssemblyPath(dll);
            Type referenceType = runtimeAssembly.GetType(
                StatefulReferenceImplementationType,
                throwOnError: true)!;
            Type contractType = runtimeAssembly.GetType(
                ReferenceContractType,
                throwOnError: true)!;
            Type keyType = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.ReferenceMapKey",
                throwOnError: true)!;
            object root = Activator.CreateInstance(referenceType)!;
            object child = Activator.CreateInstance(referenceType)!;

            Assert.Equal(2, referenceType.GetMethod("LinkCount")!.Invoke(root, null));
            Assert.Null(referenceType.GetMethod("ReadLink")!.Invoke(
                root, new object[] { 0 }));
            referenceType.GetMethod("WriteLink")!.Invoke(
                root, new object?[] { 0, child });
            Assert.Same(
                child,
                referenceType.GetMethod("ReadLink")!.Invoke(
                    root, new object[] { 0 }));
            referenceType.GetMethod("WriteLinks")!.Invoke(root, new object?[] { null });
            System.Reflection.TargetInvocationException nullLength = Assert.Throws<
                System.Reflection.TargetInvocationException>(() =>
                referenceType.GetMethod("LinkCount")!.Invoke(root, null));
            Assert.IsType<NullReferenceException>(nullLength.InnerException);
            System.Reflection.TargetInvocationException nullRead = Assert.Throws<
                System.Reflection.TargetInvocationException>(() =>
                referenceType.GetMethod("ReadLink")!.Invoke(
                    root, new object[] { 0 }));
            Assert.IsType<NullReferenceException>(nullRead.InnerException);
            System.Reflection.TargetInvocationException nullWrite = Assert.Throws<
                System.Reflection.TargetInvocationException>(() =>
                referenceType.GetMethod("WriteLink")!.Invoke(
                    root, new object?[] { 0, child }));
            Assert.IsType<NullReferenceException>(nullWrite.InnerException);
            Array links = Array.CreateInstance(contractType, 4);
            links.SetValue(child, 0);
            links.SetValue(child, 1);
            links.SetValue(root, 2);
            links.SetValue(null, 3);
            referenceType.GetMethod("WriteLinks")!.Invoke(root, new object[] { links });
            Assert.Equal(4, referenceType.GetMethod("LinkCount")!.Invoke(root, null));
            Assert.Same(
                root,
                referenceType.GetMethod("ReadLink")!.Invoke(
                    root, new object[] { 2 }));

            Type listType = typeof(List<>).MakeGenericType(contractType);
            object replacement = Activator.CreateInstance(listType)!;
            listType.GetMethod("Add")!.Invoke(replacement, new[] { child });
            referenceType.GetMethod("WriteItems")!.Invoke(root, new[] { replacement });
            Assert.Equal(1, referenceType.GetMethod("ItemCount")!.Invoke(root, null));
            Assert.Same(child, referenceType.GetMethod("ReadItem")!.Invoke(root, new object[] { 0 }));

            Assert.True((bool)referenceType.GetMethod("AddUnique")!.Invoke(
                root, new[] { child })!);
            Assert.True((bool)referenceType.GetMethod("ContainsUnique")!.Invoke(
                root, new[] { child })!);
            referenceType.GetMethod("WriteNamed")!.Invoke(
                root, new object[] { "alpha", child });
            Assert.Same(
                child,
                referenceType.GetMethod("ReadNamed")!.Invoke(
                    root, new object[] { "alpha" }));

            object key = Activator.CreateInstance(keyType)!;
            keyType.GetField("Id")!.SetValue(key, 42);
            referenceType.GetMethod("WriteByKey")!.Invoke(
                root, new[] { key, child });
            Assert.Same(
                child,
                referenceType.GetMethod("ReadByKey")!.Invoke(root, new[] { key }));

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

            Assert.Equal(1, BitConverter.ToInt32(payloads["Items"], 0));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["Items"], sizeof(int)));
            Assert.Equal(4, BitConverter.ToInt32(payloads["Links"], 0));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["Links"], sizeof(int)));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["Links"], 12));
            Assert.Equal(1UL, BitConverter.ToUInt64(payloads["Links"], 20));
            Assert.Equal(0UL, BitConverter.ToUInt64(payloads["Links"], 28));
            Assert.Equal(1, BitConverter.ToInt32(payloads["Unique"], 0));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["Unique"], sizeof(int)));
            Assert.Equal(1, BitConverter.ToInt32(payloads["Named"], 0));
            Assert.Equal(5, BitConverter.ToInt32(payloads["Named"], sizeof(int)));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["Named"], 13));
            Assert.Equal(1, BitConverter.ToInt32(payloads["ByKey"], 0));
            Assert.Equal(4, BitConverter.ToInt32(payloads["ByKey"], sizeof(int)));
            Assert.Equal(42, BitConverter.ToInt32(payloads["ByKey"], 2 * sizeof(int)));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["ByKey"], 3 * sizeof(int)));

            Acacia.Engine.IAcaciaReferenceObject attached =
                (Acacia.Engine.IAcaciaReferenceObject)root;
            attached.BindAcaciaReference(1, 2, 3, 4, 5);
            attached.ClearAcaciaReferenceScratch();
            foreach (string memberName in new[] { "Links", "Items", "Unique", "Named", "ByKey" })
            {
                Assert.Null(referenceType.GetField(
                    $"<{memberName}>k__AcaciaReferenceCollectionScratch",
                    System.Reflection.BindingFlags.Instance |
                    System.Reflection.BindingFlags.Public |
                    System.Reflection.BindingFlags.NonPublic)!.GetValue(root));
            }
            attached.InvalidateAcaciaReference(1, 2, 3, 4, 5);
            System.Reflection.TargetInvocationException collectedLength = Assert.Throws<
                System.Reflection.TargetInvocationException>(() =>
                referenceType.GetMethod("LinkCount")!.Invoke(root, null));
            InvalidOperationException collected = Assert.IsType<InvalidOperationException>(
                collectedLength.InnerException);
            Assert.NotEmpty(collected.Message);
            Assert.Equal(
                Acacia.Engine.ReferenceAttachmentState.Collected,
                attached.AcaciaReferenceAttachment.State);
        }
        finally
        {
            loadContext.Unload();
        }
    }
}
