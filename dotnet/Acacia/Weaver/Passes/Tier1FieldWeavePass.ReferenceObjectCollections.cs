using Mono.Cecil;
using Mono.Cecil.Cil;

using Acacia.Shared;
using Acacia.Weaver.ShippedMetadata;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static void CreateReferenceAggregateArrayLeaf(
        ModuleDefinition module,
        WeaveApi api,
        ReferenceObjectWeavePlan plan,
        WovenAggregateField aggregate,
        AggregateRootLeaf leaf,
        FieldDefinition synthetic,
        CanonicalDynamicField manifest,
        ReferenceAggregateRuntimeApi runtime,
        TypeReference valueWriterType,
        MethodReference valueWriterWriteCollectionValue,
        MethodReference valueWriterWriteReferenceAggregateCollectionValue)
    {
        if (leaf.ValueType is not ArrayType array || array.Rank != 1)
        {
            throw new WeaverException(
                $"reference aggregate array leaf '{leaf.StorageName}' is not a one-dimensional array.");
        }
        TypeReference elementType = module.ImportReference(array.ElementType);
        AggregateRoleCodec? codec = ValidateAggregateRole(
            module,
            synthetic,
            "element",
            manifest.ElementTag,
            elementType,
            manifest.ElementLayout);
        ValidateScalarCollectionType(
            synthetic,
            "array",
            "element",
            manifest.ElementTag,
            elementType);
        (ElementMarshalKind kind, TypeReference referenceType) = ClassifyElement(
            manifest.ElementTag,
            elementType,
            synthetic,
            manifest.ReferenceContract);
        var woven = new WovenArrayField(
            plan.Type,
            synthetic,
            manifest.ElementTag,
            elementType,
            kind,
            module.ImportReference(referenceType),
            manifest.HasInitializer)
        {
            AggregateCodec = codec,
            PreserveConstructorScratch = true,
            FieldId = leaf.FieldId,
        };
        if (codec is not null)
            CreateAggregateRoleCodecMethods(module, api, plan.Type, codec);
        leaf.Array = woven;
        leaf.CaptureElementEncoder = CreateReferenceRoleValueEncoder(
            module,
            plan.Type,
            aggregate.Field.Name + leaf.StorageName,
            elementType,
            manifest.ElementTag,
            codec,
            isHashRole: false,
            valueWriterType,
            valueWriterWriteCollectionValue,
            valueWriterWriteReferenceAggregateCollectionValue);
        leaf.Getter = CreateReferenceAggregateSequenceSnapshotGetter(
            module,
            plan.Type,
            leaf,
            elementType,
            manifest.ElementTag,
            codec,
            codec?.ContainsSerializedReferences == true
                ? runtime.ReadReferenceAggregateArraySnapshot
                : runtime.ReadArraySnapshot);
    }

    private static void CreateReferenceAggregateListLeaf(
        ModuleDefinition module,
        WeaveApi api,
        ReferenceObjectWeavePlan plan,
        WovenAggregateField aggregate,
        AggregateRootLeaf leaf,
        FieldDefinition synthetic,
        CanonicalDynamicField manifest,
        ReferenceAggregateRuntimeApi runtime,
        TypeReference valueWriterType,
        MethodReference valueWriterWriteCollectionValue,
        MethodReference valueWriterWriteReferenceAggregateCollectionValue)
    {
        if (leaf.ValueType is not GenericInstanceType list ||
            list.ElementType.FullName != ListOpenTypeFullName ||
            list.GenericArguments.Count != 1)
        {
            throw new WeaverException(
                $"reference aggregate list leaf '{leaf.StorageName}' is not List<T>.");
        }
        TypeReference elementType = module.ImportReference(list.GenericArguments[0]);
        AggregateRoleCodec? codec = ValidateAggregateRole(
            module,
            synthetic,
            "element",
            manifest.ElementTag,
            elementType,
            manifest.ElementLayout);
        ValidateScalarCollectionType(
            synthetic,
            "list",
            "element",
            manifest.ElementTag,
            elementType);
        (ElementMarshalKind kind, TypeReference _) = ClassifyElement(
            manifest.ElementTag,
            elementType,
            synthetic,
            manifest.ReferenceContract);
        var woven = new WovenListField(
            plan.Type,
            synthetic,
            manifest.ElementTag,
            elementType,
            kind,
            manifest.HasInitializer)
        {
            AggregateCodec = codec,
            PreserveConstructorScratch = true,
            FieldId = leaf.FieldId,
        };
        if (codec is not null)
            CreateAggregateRoleCodecMethods(module, api, plan.Type, codec);
        leaf.List = woven;
        leaf.CaptureElementEncoder = CreateReferenceRoleValueEncoder(
            module,
            plan.Type,
            aggregate.Field.Name + leaf.StorageName,
            elementType,
            manifest.ElementTag,
            codec,
            isHashRole: false,
            valueWriterType,
            valueWriterWriteCollectionValue,
            valueWriterWriteReferenceAggregateCollectionValue);
        leaf.Getter = CreateReferenceAggregateSequenceSnapshotGetter(
            module,
            plan.Type,
            leaf,
            elementType,
            manifest.ElementTag,
            codec,
            codec?.ContainsSerializedReferences == true
                ? runtime.ReadReferenceAggregateListSnapshot
                : runtime.ReadListSnapshot);
    }

    private static void CreateReferenceAggregateDictionaryLeaf(
        ModuleDefinition module,
        WeaveApi api,
        ReferenceObjectWeavePlan plan,
        WovenAggregateField aggregate,
        AggregateRootLeaf leaf,
        FieldDefinition synthetic,
        CanonicalDynamicField manifest,
        ReferenceAggregateRuntimeApi runtime,
        TypeReference valueWriterType,
        MethodReference valueWriterWriteCollectionValue,
        MethodReference valueWriterWriteReferenceAggregateCollectionValue)
    {
        if (leaf.ValueType is not GenericInstanceType dictionary ||
            dictionary.ElementType.FullName != DictionaryOpenTypeFullName ||
            dictionary.GenericArguments.Count != 2)
        {
            throw new WeaverException(
                $"reference aggregate dictionary leaf '{leaf.StorageName}' is not Dictionary<TKey,TValue>.");
        }
        TypeReference keyType = module.ImportReference(dictionary.GenericArguments[0]);
        TypeReference valueType = module.ImportReference(dictionary.GenericArguments[1]);
        AggregateRoleCodec? keyCodec = ValidateAggregateRole(
            module,
            synthetic,
            "key",
            manifest.KeyTag,
            keyType,
            manifest.KeyLayout);
        AggregateRoleCodec? valueCodec = ValidateAggregateRole(
            module,
            synthetic,
            "value",
            manifest.ValueTag,
            valueType,
            manifest.ValueLayout);
        if (manifest.KeyTag != ScriptFieldTagContract.Aggregate &&
            ScalarTagForType(keyType) != manifest.KeyTag)
        {
            throw new WeaverException(
                $"reference aggregate dictionary leaf '{leaf.StorageName}' has key tag/type skew.");
        }
        ValidateScalarCollectionType(
            synthetic,
            "dictionary",
            "value",
            manifest.ValueTag,
            valueType);
        (ElementMarshalKind keyKind, TypeReference _) = ClassifyElement(
            manifest.KeyTag,
            keyType,
            synthetic);
        (ElementMarshalKind valueKind, TypeReference _) = ClassifyElement(
            manifest.ValueTag,
            valueType,
            synthetic,
            manifest.ReferenceContract);
        var woven = new WovenDictionaryField(
            plan.Type,
            synthetic,
            manifest.KeyTag,
            manifest.ValueTag,
            keyType,
            valueType,
            keyKind,
            valueKind,
            manifest.HasInitializer)
        {
            KeyAggregateCodec = keyCodec,
            ValueAggregateCodec = valueCodec,
            PreserveConstructorScratch = true,
            FieldId = leaf.FieldId,
        };
        if (keyCodec is not null)
            CreateAggregateRoleCodecMethods(module, api, plan.Type, keyCodec);
        if (valueCodec is not null)
            CreateAggregateRoleCodecMethods(module, api, plan.Type, valueCodec);
        leaf.Dictionary = woven;
        leaf.CaptureKeyEncoder = CreateReferenceRoleValueEncoder(
            module,
            plan.Type,
            aggregate.Field.Name + leaf.StorageName + "Key",
            keyType,
            manifest.KeyTag,
            keyCodec,
            isHashRole: true,
            valueWriterType,
            valueWriterWriteCollectionValue,
            valueWriterWriteReferenceAggregateCollectionValue);
        leaf.CaptureValueEncoder = CreateReferenceRoleValueEncoder(
            module,
            plan.Type,
            aggregate.Field.Name + leaf.StorageName + "Value",
            valueType,
            manifest.ValueTag,
            valueCodec,
            isHashRole: false,
            valueWriterType,
            valueWriterWriteCollectionValue,
            valueWriterWriteReferenceAggregateCollectionValue);
        leaf.Getter = CreateReferenceAggregateDictionarySnapshotGetter(
            module,
            plan.Type,
            leaf,
            woven,
            valueCodec?.ContainsSerializedReferences == true
                ? runtime.ReadReferenceAggregateDictionarySnapshot
                : runtime.ReadDictionarySnapshot);
    }

    private static void CreateReferenceAggregateSetLeaf(
        ModuleDefinition module,
        WeaveApi api,
        ReferenceObjectWeavePlan plan,
        WovenAggregateField aggregate,
        AggregateRootLeaf leaf,
        FieldDefinition synthetic,
        CanonicalDynamicField manifest,
        ReferenceAggregateRuntimeApi runtime,
        TypeReference valueWriterType,
        MethodReference valueWriterWriteCollectionValue,
        MethodReference valueWriterWriteReferenceAggregateCollectionValue)
    {
        if (leaf.ValueType is not GenericInstanceType set ||
            set.ElementType.FullName != HashSetOpenTypeFullName ||
            set.GenericArguments.Count != 1)
        {
            throw new WeaverException(
                $"reference aggregate set leaf '{leaf.StorageName}' is not HashSet<T>.");
        }
        TypeReference elementType = module.ImportReference(set.GenericArguments[0]);
        AggregateRoleCodec? codec = ValidateAggregateRole(
            module,
            synthetic,
            "element",
            manifest.ElementTag,
            elementType,
            manifest.ElementLayout);
        ValidateScalarCollectionType(
            synthetic,
            "set",
            "element",
            manifest.ElementTag,
            elementType);
        (ElementMarshalKind kind, TypeReference _) = ClassifyElement(
            manifest.ElementTag,
            elementType,
            synthetic,
            manifest.ReferenceContract);
        var woven = new WovenSetField(
            plan.Type,
            synthetic,
            manifest.ElementTag,
            elementType,
            kind,
            manifest.HasInitializer)
        {
            AggregateCodec = codec,
            PreserveConstructorScratch = true,
            FieldId = leaf.FieldId,
        };
        if (codec is not null)
            CreateAggregateRoleCodecMethods(module, api, plan.Type, codec);
        leaf.Set = woven;
        leaf.CaptureElementEncoder = CreateReferenceRoleValueEncoder(
            module,
            plan.Type,
            aggregate.Field.Name + leaf.StorageName,
            elementType,
            manifest.ElementTag,
            codec,
            isHashRole: true,
            valueWriterType,
            valueWriterWriteCollectionValue,
            valueWriterWriteReferenceAggregateCollectionValue);
        leaf.Getter = CreateReferenceAggregateSequenceSnapshotGetter(
            module,
            plan.Type,
            leaf,
            elementType,
            manifest.ElementTag,
            codec,
            codec?.ContainsSerializedReferences == true
                ? runtime.ReadReferenceAggregateSetSnapshot
                : runtime.ReadSetSnapshot);
    }

    /// <summary>
    /// The whole woven array a tree codec reads as an <c>IReadOnlyList&lt;T&gt;</c>: the scratch
    /// array itself while detached, a copy of native storage while attached, and null for a
    /// null field either way.
    /// </summary>
    private static MethodDefinition CreateReferenceArraySnapshot(
        ModuleDefinition module,
        ReferenceObjectWeavePlan plan,
        ReferenceArrayFieldPlan fieldPlan,
        string memberName,
        MethodAttributes visibility,
        MethodReference isDetached,
        ReferenceAggregateRuntimeApi runtime)
    {
        WovenArrayField woven = fieldPlan.Woven;
        bool referenceAggregate = woven.AggregateCodec?.ContainsSerializedReferences == true;
        var snapshot = new MethodDefinition(
            $"<{memberName}>k__ReferenceArraySnapshot",
            visibility | MethodAttributes.HideBySig,
            module.ImportReference(woven.Field.FieldType));
        ILProcessor il = snapshot.Body.GetILProcessor();
        Instruction attached = il.Create(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldflda, plan.AttachmentField);
        il.Emit(OpCodes.Call, isDetached);
        il.Emit(OpCodes.Brfalse, attached);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldfld, woven.Field);
        il.Emit(OpCodes.Ret);
        il.Append(attached);
        il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        il.Emit(OpCodes.Ldstr, fieldPlan.Manifest.Name);
        if (referenceAggregate)
        {
            EmitReferenceAggregateCodecDelegates(module, il, woven.AggregateCodec!, woven.ElementType);
        }
        else
        {
            il.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
            EmitOptionalAggregateCodecDelegates(module, il, woven.AggregateCodec, woven.ElementType);
        }
        il.Emit(OpCodes.Call, GenericMethodOver(
            referenceAggregate ? runtime.ReadReferenceAggregateArraySnapshot : runtime.ReadArraySnapshot,
            woven.ElementType));
        il.Emit(OpCodes.Ret);
        woven.DeclaringType.Methods.Add(snapshot);
        return snapshot;
    }

    private static MethodDefinition CreateReferenceAggregateSequenceSnapshotGetter(
        ModuleDefinition module,
        TypeDefinition owner,
        AggregateRootLeaf leaf,
        TypeReference elementType,
        byte elementTag,
        AggregateRoleCodec? codec,
        MethodReference openRead)
    {
        var getter = new MethodDefinition(
            $"<{SafeGeneratedIdentifier(leaf.StorageName)}>k__ReferenceAggregateLeafGet",
            MethodAttributes.Private | MethodAttributes.HideBySig,
            module.ImportReference(leaf.ValueType));
        ILProcessor il = getter.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, checked((int)leaf.FieldId));
        il.Emit(OpCodes.Ldstr, leaf.StorageName);
        if (codec?.ContainsSerializedReferences == true)
        {
            EmitReferenceAggregateCodecDelegates(module, il, codec, elementType);
        }
        else
        {
            il.Emit(OpCodes.Ldc_I4, (int)elementTag);
            EmitOptionalAggregateCodecDelegates(module, il, codec, elementType);
        }
        il.Emit(OpCodes.Call, GenericMethodOver(openRead, elementType));
        il.Emit(OpCodes.Ret);
        owner.Methods.Add(getter);
        return getter;
    }

    private static MethodDefinition CreateReferenceAggregateDictionarySnapshotGetter(
        ModuleDefinition module,
        TypeDefinition owner,
        AggregateRootLeaf leaf,
        WovenDictionaryField woven,
        MethodReference openRead)
    {
        bool referenceAggregate =
            woven.ValueAggregateCodec?.ContainsSerializedReferences == true;
        var getter = new MethodDefinition(
            $"<{SafeGeneratedIdentifier(leaf.StorageName)}>k__ReferenceAggregateLeafGet",
            MethodAttributes.Private | MethodAttributes.HideBySig,
            module.ImportReference(leaf.ValueType));
        ILProcessor il = getter.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, checked((int)leaf.FieldId));
        il.Emit(OpCodes.Ldstr, leaf.StorageName);
        il.Emit(OpCodes.Ldc_I4, (int)woven.KeyTag);
        if (referenceAggregate)
        {
            EmitOptionalAggregateCodecDelegates(
                module,
                il,
                woven.KeyAggregateCodec,
                woven.KeyType);
            EmitReferenceAggregateCodecDelegates(
                module,
                il,
                woven.ValueAggregateCodec!,
                woven.ValueType);
        }
        else
        {
            il.Emit(OpCodes.Ldc_I4, (int)woven.ValueTag);
            EmitOptionalAggregateCodecDelegates(
                module,
                il,
                woven.KeyAggregateCodec,
                woven.KeyType);
            EmitOptionalAggregateCodecDelegates(
                module,
                il,
                woven.ValueAggregateCodec,
                woven.ValueType);
        }
        il.Emit(OpCodes.Call, GenericMethodOver(openRead, woven.KeyType, woven.ValueType));
        il.Emit(OpCodes.Ret);
        owner.Methods.Add(getter);
        return getter;
    }

}
