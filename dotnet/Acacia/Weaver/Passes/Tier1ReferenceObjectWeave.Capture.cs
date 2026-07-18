using System.Collections.Generic;
using System.Linq;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static void EmitReferenceAggregateRootSetter(
        ModuleDefinition module,
        WeaveApi api,
        MethodDefinition setter,
        WovenAggregateField woven,
        FieldDefinition attachmentField,
        MethodReference isDetached,
        MethodReference beginAggregateWrite,
        MethodReference commitAggregateWrite)
    {
        setter.Body.InitLocals = true;
        var root = new VariableDefinition(module.ImportReference(woven.Field.FieldType));
        setter.Body.Variables.Add(root);
        var nodeLocals = CreateAggregateNodeLocals(module, setter, woven.Nodes);
        var batch = new VariableDefinition(module.ImportReference(api.AggregateRootWriteBatchDef));
        setter.Body.Variables.Add(batch);
        ILProcessor il = setter.Body.GetILProcessor();

        Instruction attached = il.Create(OpCodes.Ldarg_1);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldflda, attachmentField);
        il.Emit(OpCodes.Call, isDetached);
        il.Emit(OpCodes.Brfalse, attached);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldarg_1);
        il.Emit(OpCodes.Stfld, woven.Field);
        il.Emit(OpCodes.Ret);

        il.Append(attached);
        il.Emit(OpCodes.Stloc, root);
        if (!IsValueType(woven.Field.FieldType))
        {
            EmitNormalizeAndRejectAggregateClass(
                module,
                il,
                root,
                woven.Field.FieldType,
                woven.Field.FullName);
        }
        foreach (AggregateNode node in woven.Nodes)
        {
            VariableDefinition parent = node.ParentKey.Length == 0
                ? root
                : nodeLocals[node.ParentKey];
            EmitLoadAggregateField(module, il, parent, node.Segment);
            il.Emit(OpCodes.Stloc, nodeLocals[node.Key]);
            if (!IsValueType(node.ValueType))
            {
                EmitNormalizeAndRejectAggregateClass(
                    module,
                    il,
                    nodeLocals[node.Key],
                    node.ValueType,
                    woven.Field.FullName + "." + node.Key.Replace('\u001f', '.'));
            }
        }

        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Call, beginAggregateWrite);
        il.Emit(OpCodes.Stloc, batch);
        foreach (AggregateRootLeaf leaf in woven.Leaves)
            EmitStageAggregateRootLeaf(module, api, il, batch, root, nodeLocals, leaf);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldloc, batch);
        il.Emit(OpCodes.Call, commitAggregateWrite);
        il.Emit(OpCodes.Ret);
    }

    private static MethodDefinition CreateReferenceAggregateCaptureHelper(
        ModuleDefinition module,
        WovenAggregateField woven,
        TypeReference payloadWriterType,
        MethodReference writeFixedValue,
        MethodReference writeFixedReference,
        MethodReference writeDynamicString,
        MethodReference writeDynamicArray,
        MethodReference writeDynamicList,
        MethodReference writeDynamicDictionary,
        MethodReference writeDynamicSet)
    {
        string safeName = SafeGeneratedIdentifier(woven.Field.Name);
        var method = new MethodDefinition(
            $"<{safeName}>k__CaptureReferenceAggregate",
            MethodAttributes.Family | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        method.Parameters.Add(new ParameterDefinition(
            "writer",
            ParameterAttributes.None,
            payloadWriterType));
        method.Body.InitLocals = true;
        var root = new VariableDefinition(module.ImportReference(woven.Field.FieldType));
        method.Body.Variables.Add(root);
        var nodeLocals = CreateAggregateNodeLocals(module, method, woven.Nodes);
        ILProcessor il = method.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldfld, woven.Field);
        il.Emit(OpCodes.Stloc, root);
        if (!IsValueType(woven.Field.FieldType))
        {
            EmitNormalizeAndRejectAggregateClass(
                module,
                il,
                root,
                woven.Field.FieldType,
                woven.Field.FullName);
        }
        foreach (AggregateNode node in woven.Nodes)
        {
            VariableDefinition parent = node.ParentKey.Length == 0
                ? root
                : nodeLocals[node.ParentKey];
            EmitLoadAggregateField(module, il, parent, node.Segment);
            il.Emit(OpCodes.Stloc, nodeLocals[node.Key]);
            if (!IsValueType(node.ValueType))
            {
                EmitNormalizeAndRejectAggregateClass(
                    module,
                    il,
                    nodeLocals[node.Key],
                    node.ValueType,
                    woven.Field.FullName + "." + node.Key.Replace('\u001f', '.'));
            }
        }

        foreach (AggregateRootLeaf leaf in woven.Leaves)
        {
            il.Emit(OpCodes.Ldarg_1);
            if (leaf.Scalar is WovenField scalar)
            {
                if (scalar.Kind == FieldWeaveKind.StringDynamic)
                {
                    il.Emit(OpCodes.Ldc_I4, checked((int)leaf.FieldId));
                    il.Emit(OpCodes.Ldstr, leaf.StorageName);
                    EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                    il.Emit(OpCodes.Callvirt, writeDynamicString);
                    continue;
                }
                il.Emit(OpCodes.Ldc_I4, scalar.Offset);
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                if (scalar.Kind == FieldWeaveKind.SerializedReference)
                {
                    il.Emit(OpCodes.Callvirt, writeFixedReference);
                }
                else
                {
                    il.Emit(OpCodes.Ldc_I4, (int)scalar.Tag);
                    il.Emit(OpCodes.Callvirt, GenericMethodOver(
                        writeFixedValue,
                        leaf.ValueType));
                }
                continue;
            }

            il.Emit(OpCodes.Ldc_I4, checked((int)leaf.FieldId));
            il.Emit(OpCodes.Ldstr, leaf.StorageName);
            EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
            if (leaf.Array is WovenArrayField array)
            {
                EmitReferenceValueEncoderDelegate(
                    module,
                    il,
                    leaf.CaptureElementEncoder!,
                    array.ElementType);
                il.Emit(OpCodes.Callvirt, GenericMethodOver(
                    writeDynamicArray,
                    array.ElementType));
            }
            else if (leaf.List is WovenListField list)
            {
                EmitReferenceValueEncoderDelegate(
                    module,
                    il,
                    leaf.CaptureElementEncoder!,
                    list.ElementType);
                il.Emit(OpCodes.Callvirt, GenericMethodOver(
                    writeDynamicList,
                    list.ElementType));
            }
            else if (leaf.Dictionary is WovenDictionaryField dictionary)
            {
                EmitReferenceValueEncoderDelegate(
                    module,
                    il,
                    leaf.CaptureKeyEncoder!,
                    dictionary.KeyType);
                EmitReferenceValueEncoderDelegate(
                    module,
                    il,
                    leaf.CaptureValueEncoder!,
                    dictionary.ValueType);
                il.Emit(OpCodes.Callvirt, GenericMethodOver(
                    writeDynamicDictionary,
                    dictionary.KeyType,
                    dictionary.ValueType));
            }
            else if (leaf.Set is WovenSetField set)
            {
                EmitReferenceValueEncoderDelegate(
                    module,
                    il,
                    leaf.CaptureElementEncoder!,
                    set.ElementType);
                il.Emit(OpCodes.Callvirt, GenericMethodOver(
                    writeDynamicSet,
                    set.ElementType));
            }
            else
            {
                throw new WeaverException(
                    $"reference aggregate leaf '{leaf.StorageName}' has no capture classification.");
            }
        }
        il.Emit(OpCodes.Ret);
        woven.DeclaringType.Methods.Add(method);
        return method;
    }

    private sealed class ReferenceAggregateRuntimeApi
    {
        internal ReferenceAggregateRuntimeApi(
            ModuleDefinition module,
            TypeDefinition runtimeDefinition)
        {
            ReadFixedValue = Find(module, runtimeDefinition, "ReadFixedValue", 4);
            ReadReference = Find(module, runtimeDefinition, "ReadReferenceField", 4);
            ReadDynamicString = Find(
                module,
                runtimeDefinition,
                "ReadReferenceObjectDynamicString",
                3,
                generic: false);
            ReadArraySnapshot = Find(
                module,
                runtimeDefinition,
                "ReadReferenceObjectArraySnapshot",
                6);
            ReadReferenceAggregateArraySnapshot = Find(
                module,
                runtimeDefinition,
                "ReadReferenceObjectReferenceAggregateArraySnapshot",
                5);
            ReadListSnapshot = Find(
                module,
                runtimeDefinition,
                "ReadReferenceObjectListSnapshot",
                6);
            ReadReferenceAggregateListSnapshot = Find(
                module,
                runtimeDefinition,
                "ReadReferenceObjectReferenceAggregateListSnapshot",
                5);
            ReadDictionarySnapshot = Find(
                module,
                runtimeDefinition,
                "ReadReferenceObjectDictionarySnapshot",
                9);
            ReadReferenceAggregateDictionarySnapshot = Find(
                module,
                runtimeDefinition,
                "ReadReferenceObjectReferenceAggregateDictionaryValueSnapshot",
                8);
            ReadSetSnapshot = Find(
                module,
                runtimeDefinition,
                "ReadReferenceObjectHashSetSnapshot",
                6);
            ReadReferenceAggregateSetSnapshot = Find(
                module,
                runtimeDefinition,
                "ReadReferenceObjectReferenceAggregateHashSetSnapshot",
                5);
        }

        internal MethodReference ReadFixedValue { get; }
        internal MethodReference ReadReference { get; }
        internal MethodReference ReadDynamicString { get; }
        internal MethodReference ReadArraySnapshot { get; }
        internal MethodReference ReadReferenceAggregateArraySnapshot { get; }
        internal MethodReference ReadListSnapshot { get; }
        internal MethodReference ReadReferenceAggregateListSnapshot { get; }
        internal MethodReference ReadDictionarySnapshot { get; }
        internal MethodReference ReadReferenceAggregateDictionarySnapshot { get; }
        internal MethodReference ReadSetSnapshot { get; }
        internal MethodReference ReadReferenceAggregateSetSnapshot { get; }

        private static MethodReference Find(
            ModuleDefinition module,
            TypeDefinition runtimeDefinition,
            string name,
            int parameterCount,
            bool generic = true) => module.ImportReference(
                runtimeDefinition.Methods.Single(method =>
                    method.Name == name &&
                    method.HasGenericParameters == generic &&
                    method.Parameters.Count == parameterCount));
    }

    private static WeaverException UnsupportedReferenceCollectionRole(
        ManifestType owner,
        ManifestDynamicField field,
        string expected)
        => new(
            $"reference implementation dynamic field '{owner.FullName}.{field.Name}' uses kind " +
            $"{field.Kind}, element tag {field.ElementTag}, key tag {field.KeyTag}, and value tag " +
            $"{field.ValueTag}. Reference-object mini-layouts require {expected}; the manifest and " +
            "compiled field shape are not supported as an exact top-level dynamic role.");

}
