using System.Collections.Generic;
using System.Linq;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static void EmitAggregateRootSetter(
        ModuleDefinition module,
        WeaveApi api,
        MethodDefinition setter,
        WovenAggregateField woven)
        => EmitAggregateRootWriteBody(module, api, setter, woven, woven.Leaves);

    private static void EmitAggregateRootWriteBody(
        ModuleDefinition module,
        WeaveApi api,
        MethodDefinition target,
        WovenAggregateField woven,
        IReadOnlyList<AggregateRootLeaf> leavesToStage)
    {
        target.Body.InitLocals = true;
        var root = new VariableDefinition(module.ImportReference(woven.Field.FieldType));
        target.Body.Variables.Add(root);
        var nodeLocals = CreateAggregateNodeLocals(module, target, woven.Nodes);
        var batch = new VariableDefinition(module.ImportReference(api.AggregateRootWriteBatchDef));
        target.Body.Variables.Add(batch);
        ILProcessor il = target.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_1);
        il.Emit(OpCodes.Stloc, root);
        if (!IsValueType(woven.Field.FieldType))
        {
            EmitNormalizeAndRejectAggregateClass(
                module, il, root, woven.Field.FieldType, woven.Field.FullName);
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
        il.Emit(OpCodes.Call, api.BeginAggregateRootWrite);
        il.Emit(OpCodes.Stloc, batch);
        foreach (AggregateRootLeaf leaf in leavesToStage)
        {
            EmitStageAggregateRootLeaf(module, api, il, batch, root, nodeLocals, leaf);
        }
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldloc, batch);
        il.Emit(OpCodes.Call, api.CommitAggregateRootWrite);
        il.Emit(OpCodes.Ret);
    }

    private static void EmitStageAggregateRootLeaf(
        ModuleDefinition module,
        WeaveApi api,
        ILProcessor il,
        VariableDefinition batch,
        VariableDefinition root,
        IReadOnlyDictionary<string, VariableDefinition> nodeLocals,
        AggregateRootLeaf leaf)
    {
        il.Emit(OpCodes.Ldloc, batch);
        il.Emit(OpCodes.Ldc_I4, checked((int)leaf.FieldId));
        il.Emit(OpCodes.Ldstr, leaf.StorageName);

        if (leaf.Scalar is WovenField scalar)
        {
            EmitStageAggregateScalarLeaf(module, api, il, root, nodeLocals, leaf, scalar);
            return;
        }
        if (leaf.Array is WovenArrayField array)
        {
            EmitStageAggregateArrayLeaf(module, api, il, root, nodeLocals, leaf, array);
            return;
        }
        if (leaf.List is WovenListField list)
        {
            EmitStageAggregateListLeaf(module, api, il, root, nodeLocals, leaf, list);
            return;
        }
        if (leaf.Dictionary is WovenDictionaryField dictionary)
        {
            EmitStageAggregateDictionaryLeaf(
                module, api, il, root, nodeLocals, leaf, dictionary);
            return;
        }
        if (leaf.Set is WovenSetField set)
        {
            EmitStageAggregateSetLeaf(module, api, il, root, nodeLocals, leaf, set);
            return;
        }
        throw new WeaverException(
            $"aggregate root leaf '{leaf.StorageName}' has no staging classification.");
    }

    private static void EmitStageAggregateScalarLeaf(
        ModuleDefinition module,
        WeaveApi api,
        ILProcessor il,
        VariableDefinition root,
        IReadOnlyDictionary<string, VariableDefinition> nodeLocals,
        AggregateRootLeaf leaf,
        WovenField scalar)
    {
        MethodReference method;
        switch (scalar.Kind)
        {
            case FieldWeaveKind.Value:
                il.Emit(OpCodes.Ldc_I4, scalar.Offset);
                il.Emit(OpCodes.Ldc_I4, (int)scalar.Tag);
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = GenericMethodOver(api.AggregateRootStageValue, leaf.ValueType);
                break;
            case FieldWeaveKind.AssetRef:
                il.Emit(OpCodes.Ldc_I4, scalar.Offset);
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = GenericMethodOver(
                    api.AggregateRootStageAssetRef,
                    scalar.ReferenceElement!);
                break;
            case FieldWeaveKind.NodeRef:
                il.Emit(OpCodes.Ldc_I4, scalar.Offset);
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = GenericMethodOver(api.AggregateRootStageNodeRef, leaf.ValueType);
                break;
            case FieldWeaveKind.ComponentRef:
                il.Emit(OpCodes.Ldc_I4, scalar.Offset);
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = GenericMethodOver(api.AggregateRootStageComponentRef, leaf.ValueType);
                break;
            case FieldWeaveKind.SerializedReference:
                il.Emit(OpCodes.Ldc_I4, scalar.Offset);
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = GenericMethodOver(
                    api.AggregateRootStageSerializedReference,
                    leaf.ValueType);
                break;
            case FieldWeaveKind.StringDynamic:
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = api.AggregateRootStageString;
                break;
            default:
                throw new WeaverException(
                    $"aggregate root leaf '{leaf.StorageName}' has unsupported scalar staging kind " +
                    $"{scalar.Kind}.");
        }
        il.Emit(OpCodes.Callvirt, method);
    }

    private static void EmitStageAggregateArrayLeaf(
        ModuleDefinition module,
        WeaveApi api,
        ILProcessor il,
        VariableDefinition root,
        IReadOnlyDictionary<string, VariableDefinition> nodeLocals,
        AggregateRootLeaf leaf,
        WovenArrayField array)
    {
        MethodReference method;
        switch (array.ElementKind)
        {
            case ElementMarshalKind.Value:
                il.Emit(OpCodes.Ldc_I4, (int)array.ElementTag);
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = GenericMethodOver(api.AggregateRootStageArrayValue, array.ElementType);
                break;
            case ElementMarshalKind.String:
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = api.AggregateRootStageArrayStrings;
                break;
            case ElementMarshalKind.AssetRef:
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = GenericMethodOver(
                    api.AggregateRootStageArrayAssetRefs,
                    array.RefTypeArg);
                break;
            case ElementMarshalKind.NodeRef:
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = GenericMethodOver(api.AggregateRootStageArrayNodeRefs, array.ElementType);
                break;
            case ElementMarshalKind.ComponentRef:
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = GenericMethodOver(
                    api.AggregateRootStageArrayComponentRefs,
                    array.ElementType);
                break;
            case ElementMarshalKind.Aggregate:
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                if (array.AggregateCodec!.ContainsSerializedReferences)
                {
                    EmitReferenceAggregateCodecDelegates(
                        module,
                        il,
                        array.AggregateCodec,
                        array.ElementType);
                    method = GenericMethodOver(
                        api.AggregateRootStageArrayReferenceAggregate,
                        array.ElementType);
                }
                else
                {
                    EmitRequiredAggregateEncodeDelegate(
                        module,
                        il,
                        array.AggregateCodec,
                        array.ElementType);
                    method = GenericMethodOver(
                        api.AggregateRootStageArrayAggregate,
                        array.ElementType);
                }
                break;
            case ElementMarshalKind.SerializedReference:
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = GenericMethodOver(
                    api.AggregateRootStageArraySerializedReferences,
                    array.ElementType);
                break;
            default:
                throw new WeaverException(
                    $"aggregate array leaf '{leaf.StorageName}' has unsupported staging kind " +
                    $"{array.ElementKind}.");
        }
        il.Emit(OpCodes.Callvirt, method);
    }

    private static void EmitStageAggregateListLeaf(
        ModuleDefinition module,
        WeaveApi api,
        ILProcessor il,
        VariableDefinition root,
        IReadOnlyDictionary<string, VariableDefinition> nodeLocals,
        AggregateRootLeaf leaf,
        WovenListField list)
    {
        MethodReference method;
        switch (list.ElementKind)
        {
            case ElementMarshalKind.Value:
                il.Emit(OpCodes.Ldc_I4, (int)list.ElementTag);
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = GenericMethodOver(api.AggregateRootStageListValue, list.ElementType);
                break;
            case ElementMarshalKind.String:
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = api.AggregateRootStageListStrings;
                break;
            case ElementMarshalKind.AssetRef:
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = GenericMethodOver(
                    api.AggregateRootStageListAssetRefs,
                    list.ElementType);
                break;
            case ElementMarshalKind.NodeRef:
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = GenericMethodOver(api.AggregateRootStageListNodeRefs, list.ElementType);
                break;
            case ElementMarshalKind.ComponentRef:
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = GenericMethodOver(
                    api.AggregateRootStageListComponentRefs,
                    list.ElementType);
                break;
            case ElementMarshalKind.Aggregate:
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                if (list.AggregateCodec!.ContainsSerializedReferences)
                {
                    EmitReferenceAggregateCodecDelegates(
                        module,
                        il,
                        list.AggregateCodec,
                        list.ElementType);
                    method = GenericMethodOver(
                        api.AggregateRootStageListReferenceAggregate,
                        list.ElementType);
                }
                else
                {
                    EmitRequiredAggregateEncodeDelegate(
                        module,
                        il,
                        list.AggregateCodec,
                        list.ElementType);
                    method = GenericMethodOver(
                        api.AggregateRootStageListAggregate,
                        list.ElementType);
                }
                break;
            case ElementMarshalKind.SerializedReference:
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = GenericMethodOver(
                    api.AggregateRootStageListSerializedReferences,
                    list.ElementType);
                break;
            default:
                throw new WeaverException(
                    $"aggregate list leaf '{leaf.StorageName}' has unsupported staging kind " +
                    $"{list.ElementKind}.");
        }
        il.Emit(OpCodes.Callvirt, method);
    }

    private static void EmitStageAggregateDictionaryLeaf(
        ModuleDefinition module,
        WeaveApi api,
        ILProcessor il,
        VariableDefinition root,
        IReadOnlyDictionary<string, VariableDefinition> nodeLocals,
        AggregateRootLeaf leaf,
        WovenDictionaryField dictionary)
    {
        bool aggregate = dictionary.KeyKind == ElementMarshalKind.Aggregate ||
                         dictionary.ValueKind == ElementMarshalKind.Aggregate;
        bool referenceAggregate =
            dictionary.ValueAggregateCodec?.ContainsSerializedReferences == true;
        MethodReference open;
        il.Emit(OpCodes.Ldc_I4, (int)dictionary.KeyTag);
        if (dictionary.ValueKind == ElementMarshalKind.SerializedReference)
        {
            EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
            EmitOptionalAggregateCodecDelegates(
                module, il, dictionary.KeyAggregateCodec, dictionary.KeyType);
            open = api.AggregateRootStageDictionarySerializedReferences;
        }
        else if (referenceAggregate)
        {
            EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
            EmitOptionalAggregateCodecDelegates(
                module, il, dictionary.KeyAggregateCodec, dictionary.KeyType);
            EmitReferenceAggregateCodecDelegates(
                module,
                il,
                dictionary.ValueAggregateCodec!,
                dictionary.ValueType);
            open = api.AggregateRootStageDictionaryReferenceAggregate;
        }
        else if (aggregate)
        {
            il.Emit(OpCodes.Ldc_I4, (int)dictionary.ValueTag);
            EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
            EmitOptionalAggregateCodecDelegates(
                module, il, dictionary.KeyAggregateCodec, dictionary.KeyType);
            EmitOptionalAggregateCodecDelegates(
                module, il, dictionary.ValueAggregateCodec, dictionary.ValueType);
            open = api.AggregateRootStageDictionaryAggregate;
        }
        else
        {
            switch (dictionary.ValueKind)
            {
                case ElementMarshalKind.AssetRef:
                    EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                    open = api.AggregateRootStageDictionaryAssetRefs;
                    break;
                case ElementMarshalKind.NodeRef:
                    EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                    open = api.AggregateRootStageDictionaryNodeRefs;
                    break;
                case ElementMarshalKind.ComponentRef:
                    EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                    open = api.AggregateRootStageDictionaryComponentRefs;
                    break;
                default:
                    il.Emit(OpCodes.Ldc_I4, (int)dictionary.ValueTag);
                    EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                    open = api.AggregateRootStageDictionaryValue;
                    break;
            }
        }
        il.Emit(OpCodes.Callvirt, GenericMethodOver(
            open,
            dictionary.KeyType,
            dictionary.ValueType));
    }

    private static void EmitStageAggregateSetLeaf(
        ModuleDefinition module,
        WeaveApi api,
        ILProcessor il,
        VariableDefinition root,
        IReadOnlyDictionary<string, VariableDefinition> nodeLocals,
        AggregateRootLeaf leaf,
        WovenSetField set)
    {
        MethodReference method;
        switch (set.ElementKind)
        {
            case ElementMarshalKind.Aggregate:
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                if (set.AggregateCodec!.ContainsSerializedReferences)
                {
                    EmitReferenceAggregateCodecDelegates(
                        module,
                        il,
                        set.AggregateCodec,
                        set.ElementType);
                    method = GenericMethodOver(
                        api.AggregateRootStageHashSetReferenceAggregate,
                        set.ElementType);
                }
                else
                {
                    EmitRequiredAggregateEncodeDelegate(
                        module,
                        il,
                        set.AggregateCodec,
                        set.ElementType);
                    method = GenericMethodOver(
                        api.AggregateRootStageHashSetAggregate,
                        set.ElementType);
                }
                break;
            case ElementMarshalKind.AssetRef:
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = GenericMethodOver(
                    api.AggregateRootStageHashSetAssetRefs,
                    set.ElementType);
                break;
            case ElementMarshalKind.NodeRef:
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = GenericMethodOver(
                    api.AggregateRootStageHashSetNodeRefs,
                    set.ElementType);
                break;
            case ElementMarshalKind.ComponentRef:
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = GenericMethodOver(
                    api.AggregateRootStageHashSetComponentRefs,
                    set.ElementType);
                break;
            case ElementMarshalKind.SerializedReference:
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = GenericMethodOver(
                    api.AggregateRootStageHashSetSerializedReferences,
                    set.ElementType);
                break;
            default:
                il.Emit(OpCodes.Ldc_I4, (int)set.ElementTag);
                EmitLoadAggregateRootLeafValue(module, il, root, nodeLocals, leaf);
                method = GenericMethodOver(
                    api.AggregateRootStageHashSetValue,
                    set.ElementType);
                break;
        }
        il.Emit(OpCodes.Callvirt, method);
    }

}
