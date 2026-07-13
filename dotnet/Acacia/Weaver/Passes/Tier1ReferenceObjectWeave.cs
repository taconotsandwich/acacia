using System.Collections.Generic;
using System.Linq;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private const string ReferenceAttachmentFullName =
        "Acacia.Engine.ReferenceAttachment";
    private const string ReferenceAttachmentFieldName =
        "<AcaciaReferenceAttachment>k__AcaciaWeaver";
    private const string ReferencePayloadWriterFullName =
        "Acacia.Engine.AcaciaReferencePayloadWriter";
    private const string ReferenceRuntimeFullName =
        "Acacia.Engine.ScriptReferenceRuntime";

    private static List<ReferenceObjectWeavePlan> BuildReferenceObjectPlans(
        ModuleDefinition module,
        IReadOnlyList<ManifestType> referenceTypes)
    {
        Dictionary<FieldDefinition, WovenAggregateField> aggregatePlan =
            BuildAggregatePlan(module, referenceTypes);
        var plans = new List<ReferenceObjectWeavePlan>(referenceTypes.Count);
        foreach (ManifestType manifestType in referenceTypes)
        {
            ResolvedManifestType resolvedType = ResolveManifestType(
                module,
                manifestType.FullName);
            if (resolvedType.Definition.Module != module)
            {
                throw new WeaverException(
                    $"ECS reference type '{manifestType.FullName}' is not local to assembly " +
                    $"'{module.Assembly.Name.Name}'.");
            }
            TypeDefinition type = resolvedType.Definition;
            if (type.Fields.Any(field => field.Name == ReferenceAttachmentFieldName) ||
                type.Properties.Any(property => property.Name == "AcaciaReferenceAttachment") ||
                type.Methods.Any(method =>
                    method.Name is "BindAcaciaReference" or "InvalidateAcaciaReference" or
                        "CaptureAcaciaReferencePayload" or "ClearAcaciaReferenceScratch"))
            {
                throw new WeaverException(
                    $"reference implementation '{manifestType.FullName}' collides with Weaver-owned " +
                    "attachment or payload-capture members.");
            }
            int[] offsets = ComputeLayout(manifestType.FixedFields);
            var fields = new List<ReferenceScratchFieldPlan>(manifestType.FixedFields.Count);
            for (int index = 0; index < manifestType.FixedFields.Count; index++)
            {
                ManifestField manifestField = manifestType.FixedFields[index];
                if (manifestField.MemberPath.Count != 1)
                    continue;
                (TypeDefinition Declaring, FieldDefinition Field)? located =
                    LocateField(type, manifestField.MemberPath[0]);
                if (located is null)
                {
                    throw new WeaverException(
                        $"reference implementation '{manifestType.FullName}' has no instance field " +
                        $"'{manifestField.MemberPath[0]}' named by its mini-layout.");
                }
                TypeReference effectiveFieldType = ResolveClosedFieldType(
                    module,
                    resolvedType.ClosedType,
                    located.Value.Declaring,
                    located.Value.Field.FieldType);
                (FieldWeaveKind kind, TypeReference? referenceElement) =
                    ClassifyField(
                        manifestField,
                        located.Value.Field,
                        effectiveFieldType);
                if (kind is not FieldWeaveKind.Value and not FieldWeaveKind.SerializedReference)
                {
                    throw new WeaverException(
                        $"reference implementation field '{located.Value.Field.FullName}' uses fixed " +
                        $"storage kind {kind}, which the reference payload writer cannot capture exactly.");
                }
                var woven = new WovenField(
                    located.Value.Declaring,
                    located.Value.Field,
                    offsets[index],
                    manifestField.Size,
                    manifestField.Tag,
                    kind,
                    referenceElement,
                    manifestField.HasInitializer)
                {
                    StorageName = manifestField.Name,
                    FieldId = CanonicalFieldId(manifestType, manifestField.Name),
                };
                fields.Add(new ReferenceScratchFieldPlan(woven, effectiveFieldType));
            }

            var dynamicStrings = new List<ReferenceDynamicStringFieldPlan>();
            var arrays = new List<ReferenceArrayFieldPlan>();
            var lists = new List<ReferenceListFieldPlan>();
            var dictionaries = new List<ReferenceDictionaryFieldPlan>();
            var sets = new List<ReferenceSetFieldPlan>();
            var dynamicFields = new HashSet<FieldDefinition>();
            foreach (ManifestDynamicField dynamicField in manifestType.DynamicFields.Where(
                         field => field.MemberPath.Count == 1))
            {
                (TypeDefinition Declaring, FieldDefinition Field)? located =
                    LocateField(type, dynamicField.MemberPath[0]);
                if (located is null)
                {
                    throw new WeaverException(
                        $"reference implementation '{manifestType.FullName}' has no instance field " +
                        $"'{dynamicField.MemberPath[0]}' named by dynamic mini-layout field " +
                        $"'{dynamicField.Name}'.");
                }
                if (!dynamicFields.Add(located.Value.Field))
                {
                    throw new WeaverException(
                        $"reference implementation '{manifestType.FullName}' maps more than one dynamic " +
                        $"mini-layout field to '{located.Value.Field.FullName}'.");
                }

                FieldDefinition definition = located.Value.Field;
                TypeReference effectiveFieldType = ResolveClosedFieldType(
                    module,
                    resolvedType.ClosedType,
                    located.Value.Declaring,
                    definition.FieldType);
                switch (dynamicField.Kind)
                {
                    case DynamicScalarKind:
                        {
                            if (dynamicField.ValueTag != DynamicStringTypeTag ||
                                effectiveFieldType.FullName != StringFullName)
                            {
                                throw UnsupportedReferenceCollectionRole(
                                    manifestType,
                                    dynamicField,
                                    "a top-level dynamic string scalar");
                            }
                            var woven = new WovenField(
                                located.Value.Declaring,
                                definition,
                                0,
                                0,
                                DynamicStringTypeTag,
                                FieldWeaveKind.StringDynamic,
                                null,
                                dynamicField.HasInitializer)
                            {
                                StorageName = dynamicField.Name,
                                FieldId = CanonicalFieldId(manifestType, dynamicField.Name),
                            };
                            dynamicStrings.Add(
                                new ReferenceDynamicStringFieldPlan(dynamicField, woven));
                            break;
                        }

                    case DynamicArrayKind:
                        {
                            if (!IsDefinedCollectionElementTag(dynamicField.ElementTag))
                            {
                                throw UnsupportedReferenceCollectionRole(
                                    manifestType,
                                    dynamicField,
                                    "a top-level array with a supported schema-5 role");
                            }
                            if (effectiveFieldType is not ArrayType arrayType || arrayType.Rank != 1)
                            {
                                throw new WeaverException(
                                    $"reference implementation field '{definition.FullName}' is tagged as " +
                                    "a dynamic array, but its compiled type is not a single-dimension T[].");
                            }
                            TypeReference elementType = module.ImportReference(arrayType.ElementType);
                            AggregateRoleCodec? aggregateCodec = ValidateAggregateRole(
                                module,
                                definition,
                                "element",
                                dynamicField.ElementTag,
                                elementType,
                                dynamicField.ElementLayout);
                            ValidateScalarCollectionType(
                                definition,
                                "array",
                                "element",
                                dynamicField.ElementTag,
                                elementType);
                            (ElementMarshalKind elementKind, TypeReference referenceType) =
                                ClassifyElement(
                                    dynamicField.ElementTag,
                                    elementType,
                                    definition,
                                    dynamicField.ReferenceContract);
                            var woven = new WovenArrayField(
                                located.Value.Declaring,
                                definition,
                                dynamicField.ElementTag,
                                elementType,
                                elementKind,
                                module.ImportReference(referenceType),
                                dynamicField.HasInitializer)
                            {
                                AggregateCodec = aggregateCodec,
                                PreserveConstructorScratch = true,
                                FieldId = CanonicalFieldId(manifestType, dynamicField.Name),
                            };
                            arrays.Add(new ReferenceArrayFieldPlan(dynamicField, woven));
                            break;
                        }

                    case DynamicListKind:
                        {
                            if (!IsDefinedCollectionElementTag(dynamicField.ElementTag))
                            {
                                throw UnsupportedReferenceCollectionRole(
                                    manifestType,
                                    dynamicField,
                                    "a top-level list with a supported schema-5 role");
                            }
                            if (effectiveFieldType is not GenericInstanceType listType ||
                                listType.ElementType.FullName != ListOpenTypeFullName ||
                                listType.GenericArguments.Count != 1)
                            {
                                throw new WeaverException(
                                    $"reference implementation field '{definition.FullName}' is tagged as " +
                                    "a dynamic list, but its compiled type is not List<T>.");
                            }
                            TypeReference elementType = module.ImportReference(listType.GenericArguments[0]);
                            AggregateRoleCodec? aggregateCodec = ValidateAggregateRole(
                                module,
                                definition,
                                "element",
                                dynamicField.ElementTag,
                                elementType,
                                dynamicField.ElementLayout);
                            ValidateScalarCollectionType(
                                definition,
                                "list",
                                "element",
                                dynamicField.ElementTag,
                                elementType);
                            (ElementMarshalKind elementKind, TypeReference _) = ClassifyElement(
                                dynamicField.ElementTag,
                                elementType,
                                definition,
                                dynamicField.ReferenceContract);
                            var woven = new WovenListField(
                                located.Value.Declaring,
                                definition,
                                dynamicField.ElementTag,
                                elementType,
                                elementKind,
                                dynamicField.HasInitializer)
                            {
                                AggregateCodec = aggregateCodec,
                                PreserveConstructorScratch = true,
                                FieldId = CanonicalFieldId(manifestType, dynamicField.Name),
                            };
                            lists.Add(new ReferenceListFieldPlan(dynamicField, woven));
                            break;
                        }

                    case DynamicDictionaryKind:
                        {
                            if (!IsSupportedDictionaryKeyTag(dynamicField.KeyTag) ||
                                !IsDefinedCollectionElementTag(dynamicField.ValueTag))
                            {
                                throw UnsupportedReferenceCollectionRole(
                                    manifestType,
                                    dynamicField,
                                    "a top-level dictionary with a supported scalar/string/aggregate " +
                                    "key and schema-5 value role");
                            }
                            if (effectiveFieldType is not GenericInstanceType dictionaryType ||
                                dictionaryType.ElementType.FullName != DictionaryOpenTypeFullName ||
                                dictionaryType.GenericArguments.Count != 2)
                            {
                                throw new WeaverException(
                                    $"reference implementation field '{definition.FullName}' is tagged as " +
                                    "a dynamic dictionary, but its compiled type is not " +
                                    "Dictionary<TKey,TValue>.");
                            }
                            TypeReference keyType =
                                module.ImportReference(dictionaryType.GenericArguments[0]);
                            TypeReference valueType =
                                module.ImportReference(dictionaryType.GenericArguments[1]);
                            AggregateRoleCodec? keyCodec = ValidateAggregateRole(
                                module,
                                definition,
                                "key",
                                dynamicField.KeyTag,
                                keyType,
                                dynamicField.KeyLayout);
                            AggregateRoleCodec? valueCodec = ValidateAggregateRole(
                                module,
                                definition,
                                "value",
                                dynamicField.ValueTag,
                                valueType,
                                dynamicField.ValueLayout);
                            if (dynamicField.KeyTag != AggregateCollectionTypeTag)
                            {
                                byte? compiledKeyTag = ScalarTagForType(keyType);
                                if (compiledKeyTag != dynamicField.KeyTag)
                                {
                                    throw new WeaverException(
                                        $"reference implementation dictionary field " +
                                        $"'{definition.FullName}' carries key tag {dynamicField.KeyTag}, " +
                                        $"but compiled key type '{keyType.FullName}' maps to " +
                                        $"{(compiledKeyTag is null ? "no supported key tag" : $"tag {compiledKeyTag.Value}")}.");
                                }
                            }
                            ValidateScalarCollectionType(
                                definition,
                                "dictionary",
                                "value",
                                dynamicField.ValueTag,
                                valueType);
                            (ElementMarshalKind keyKind, TypeReference _) = ClassifyElement(
                                dynamicField.KeyTag, keyType, definition);
                            (ElementMarshalKind valueKind, TypeReference _) = ClassifyElement(
                                dynamicField.ValueTag,
                                valueType,
                                definition,
                                dynamicField.ReferenceContract);
                            var woven = new WovenDictionaryField(
                                located.Value.Declaring,
                                definition,
                                dynamicField.KeyTag,
                                dynamicField.ValueTag,
                                keyType,
                                valueType,
                                keyKind,
                                valueKind,
                                dynamicField.HasInitializer)
                            {
                                KeyAggregateCodec = keyCodec,
                                ValueAggregateCodec = valueCodec,
                                PreserveConstructorScratch = true,
                                FieldId = CanonicalFieldId(manifestType, dynamicField.Name),
                            };
                            dictionaries.Add(new ReferenceDictionaryFieldPlan(dynamicField, woven));
                            break;
                        }

                    case DynamicSetKind:
                        {
                            if (!IsDefinedCollectionElementTag(dynamicField.ElementTag))
                            {
                                throw UnsupportedReferenceCollectionRole(
                                    manifestType,
                                    dynamicField,
                                    "a top-level hash set with a supported schema-5 role");
                            }
                            if (effectiveFieldType is not GenericInstanceType setType ||
                                setType.ElementType.FullName != HashSetOpenTypeFullName ||
                                setType.GenericArguments.Count != 1)
                            {
                                throw new WeaverException(
                                    $"reference implementation field '{definition.FullName}' is tagged as " +
                                    "a dynamic set, but its compiled type is not HashSet<T>.");
                            }
                            TypeReference elementType = module.ImportReference(setType.GenericArguments[0]);
                            AggregateRoleCodec? aggregateCodec = ValidateAggregateRole(
                                module,
                                definition,
                                "element",
                                dynamicField.ElementTag,
                                elementType,
                                dynamicField.ElementLayout);
                            ValidateScalarCollectionType(
                                definition,
                                "set",
                                "element",
                                dynamicField.ElementTag,
                                elementType);
                            (ElementMarshalKind elementKind, TypeReference _) = ClassifyElement(
                                dynamicField.ElementTag,
                                elementType,
                                definition,
                                dynamicField.ReferenceContract);
                            var woven = new WovenSetField(
                                located.Value.Declaring,
                                definition,
                                dynamicField.ElementTag,
                                elementType,
                                elementKind,
                                dynamicField.HasInitializer)
                            {
                                AggregateCodec = aggregateCodec,
                                PreserveConstructorScratch = true,
                                FieldId = CanonicalFieldId(manifestType, dynamicField.Name),
                            };
                            sets.Add(new ReferenceSetFieldPlan(dynamicField, woven));
                            break;
                        }

                    default:
                        throw UnsupportedReferenceCollectionRole(
                            manifestType,
                            dynamicField,
                            "a top-level dynamic string, array, list, dictionary, or hash set with " +
                            "supported schema-5 roles");
                }
            }
            var aggregates = new List<WovenAggregateField>();
            foreach (ManifestAggregateField aggregateManifest in manifestType.AggregateFields.Where(
                         aggregate => aggregate.MemberPath.Count == 1))
            {
                (TypeDefinition Declaring, FieldDefinition Field)? located =
                    LocateField(type, aggregateManifest.MemberPath[0]);
                if (located is null ||
                    !aggregatePlan.TryGetValue(
                        located.Value.Field,
                        out WovenAggregateField? aggregate))
                {
                    throw new WeaverException(
                        $"reference implementation '{manifestType.FullName}' aggregate root " +
                        $"'{aggregateManifest.Name}' has no compiled weave plan.");
                }
                aggregates.Add(aggregate);
            }
            foreach (WovenAggregateField aggregate in aggregates)
            {
                aggregate.PreserveConstructorScratch = true;
            }

            plans.Add(new ReferenceObjectWeavePlan(
                type,
                resolvedType.ClosedType,
                manifestType,
                fields,
                dynamicStrings,
                arrays,
                lists,
                dictionaries,
                sets,
                aggregates));
        }
        return plans;
    }

    private static TypeReference ResolveClosedFieldType(
        ModuleDefinition module,
        TypeReference closedOwner,
        TypeDefinition declaringType,
        TypeReference fieldType)
    {
        TypeReference? current = closedOwner;
        var visited = new HashSet<string>(StringComparer.Ordinal);
        while (current is not null)
        {
            string key = CanonicalClosedCecilTypeName(current);
            if (!visited.Add(key))
                break;
            TypeDefinition? definition = SafeResolve(current);
            if (definition is null)
                break;
            if (ReferenceEquals(definition, declaringType))
            {
                return module.ImportReference(
                    InflateTypeReference(fieldType, current as GenericInstanceType));
            }
            current = definition.BaseType is null
                ? null
                : InflateTypeReference(
                    definition.BaseType,
                    current as GenericInstanceType);
        }
        throw new WeaverException(
            $"cannot resolve closed declaring context for inherited field " +
            $"'{declaringType.FullName}::{fieldType.FullName}' from " +
            $"'{closedOwner.FullName}'.");
    }

    private static void CreateReferenceAggregateFields(
        ModuleDefinition module,
        WeaveApi api,
        ReferenceObjectWeavePlan plan,
        MethodReference isDetached,
        TypeDefinition runtimeDefinition,
        MethodReference beginAggregateWrite,
        MethodReference commitAggregateWrite,
        TypeReference payloadWriterType,
        MethodReference writeFixedValue,
        MethodReference writeFixedReference,
        MethodReference writeDynamicString,
        MethodReference writeDynamicArray,
        MethodReference writeDynamicList,
        MethodReference writeDynamicDictionary,
        MethodReference writeDynamicSet,
        TypeReference valueWriterType,
        MethodReference valueWriterWriteCollectionValue,
        MethodReference valueWriterWriteReferenceAggregateCollectionValue)
    {
        var runtime = new ReferenceAggregateRuntimeApi(module, runtimeDefinition);
        foreach (WovenAggregateField aggregate in plan.Aggregates)
        {
            string propertyName = aggregate.Field.Name;
            aggregate.Field.Name = $"<{propertyName}>k__AcaciaReferenceAggregateScratch";
            aggregate.Field.Attributes |= FieldAttributes.NotSerialized;

            foreach (AggregateRootLeaf leaf in aggregate.Leaves)
            {
                CreateReferenceAggregateLeaf(
                    module,
                    api,
                    plan,
                    aggregate,
                    leaf,
                    runtime,
                    valueWriterType,
                    valueWriterWriteCollectionValue,
                    valueWriterWriteReferenceAggregateCollectionValue);
            }

            string safeName = SafeGeneratedIdentifier(propertyName);
            var attachedGetter = new MethodDefinition(
                $"<{safeName}>k__ReferenceAggregateAttachedGet",
                MethodAttributes.Private | MethodAttributes.HideBySig,
                module.ImportReference(aggregate.Field.FieldType));
            EmitAggregateRootGetter(module, attachedGetter, aggregate);
            plan.Type.Methods.Add(attachedGetter);

            MethodAttributes visibility = AccessorVisibility(aggregate.Field);
            var getter = new MethodDefinition(
                "get_" + propertyName,
                visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
                module.ImportReference(aggregate.Field.FieldType));
            ILProcessor getterIl = getter.Body.GetILProcessor();
            Instruction attachedRead = getterIl.Create(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldflda, plan.AttachmentField);
            getterIl.Emit(OpCodes.Call, isDetached);
            getterIl.Emit(OpCodes.Brfalse, attachedRead);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldfld, aggregate.Field);
            getterIl.Emit(OpCodes.Ret);
            getterIl.Append(attachedRead);
            getterIl.Emit(OpCodes.Call, attachedGetter);
            getterIl.Emit(OpCodes.Ret);
            plan.Type.Methods.Add(getter);
            aggregate.Getter = getter;

            var setter = new MethodDefinition(
                "set_" + propertyName,
                visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
                module.TypeSystem.Void);
            setter.Parameters.Add(new ParameterDefinition(
                "value",
                ParameterAttributes.None,
                module.ImportReference(aggregate.Field.FieldType)));
            EmitReferenceAggregateRootSetter(
                module,
                api,
                setter,
                aggregate,
                plan.AttachmentField,
                isDetached,
                beginAggregateWrite,
                commitAggregateWrite);
            plan.Type.Methods.Add(setter);
            aggregate.Setter = setter;

            var property = new PropertyDefinition(
                propertyName,
                PropertyAttributes.None,
                module.ImportReference(aggregate.Field.FieldType))
            {
                GetMethod = getter,
                SetMethod = setter,
            };
            foreach (CustomAttribute attribute in aggregate.Field.CustomAttributes)
                property.CustomAttributes.Add(attribute);
            plan.Type.Properties.Add(property);

            aggregate.ReferenceCaptureHelper = CreateReferenceAggregateCaptureHelper(
                module,
                aggregate,
                payloadWriterType,
                writeFixedValue,
                writeFixedReference,
                writeDynamicString,
                writeDynamicArray,
                writeDynamicList,
                writeDynamicDictionary,
                writeDynamicSet);
        }
    }

    private static void CreateReferenceAggregateLeaf(
        ModuleDefinition module,
        WeaveApi api,
        ReferenceObjectWeavePlan plan,
        WovenAggregateField aggregate,
        AggregateRootLeaf leaf,
        ReferenceAggregateRuntimeApi runtime,
        TypeReference valueWriterType,
        MethodReference valueWriterWriteCollectionValue,
        MethodReference valueWriterWriteReferenceAggregateCollectionValue)
    {
        var synthetic = new FieldDefinition(
            leaf.StorageName,
            FieldAttributes.Private,
            module.ImportReference(leaf.ValueType));
        plan.Type.Fields.Add(synthetic);
        try
        {
            if (leaf.FixedField is not null)
            {
                ManifestField manifest = leaf.FixedField;
                (FieldWeaveKind kind, TypeReference? referenceType) =
                    ClassifyAggregateFixedLeaf(manifest, leaf.ValueType, synthetic);
                if (kind is not FieldWeaveKind.Value and not FieldWeaveKind.SerializedReference)
                {
                    throw new WeaverException(
                        $"reference aggregate fixed leaf '{leaf.StorageName}' uses unsupported " +
                        $"reference-object storage kind {kind}.");
                }
                var scalar = new WovenField(
                    plan.Type,
                    synthetic,
                    leaf.FixedOffset,
                    manifest.Size,
                    manifest.Tag,
                    kind,
                    referenceType,
                    manifest.HasInitializer)
                {
                    StorageName = leaf.StorageName,
                    FieldId = leaf.FieldId,
                };
                leaf.Scalar = scalar;
                leaf.Getter = CreateReferenceAggregateFixedLeafGetter(
                    module,
                    plan.Type,
                    leaf,
                    scalar,
                    runtime);
                return;
            }

            ManifestDynamicField dynamic = leaf.DynamicField!;
            if (dynamic.Kind == DynamicScalarKind)
            {
                if (dynamic.ValueTag != DynamicStringTypeTag ||
                    leaf.ValueType.FullName != StringFullName)
                {
                    throw new WeaverException(
                        $"reference aggregate dynamic leaf '{leaf.StorageName}' is not a string scalar.");
                }
                leaf.Scalar = new WovenField(
                    plan.Type,
                    synthetic,
                    0,
                    0,
                    DynamicStringTypeTag,
                    FieldWeaveKind.StringDynamic,
                    null,
                    dynamic.HasInitializer)
                {
                    StorageName = leaf.StorageName,
                    FieldId = leaf.FieldId,
                };
                leaf.Getter = CreateReferenceAggregateStringLeafGetter(
                    module,
                    plan.Type,
                    leaf,
                    runtime.ReadDynamicString);
                return;
            }

            switch (dynamic.Kind)
            {
                case DynamicArrayKind:
                    CreateReferenceAggregateArrayLeaf(
                        module,
                        api,
                        plan,
                        aggregate,
                        leaf,
                        synthetic,
                        dynamic,
                        runtime,
                        valueWriterType,
                        valueWriterWriteCollectionValue,
                        valueWriterWriteReferenceAggregateCollectionValue);
                    break;
                case DynamicListKind:
                    CreateReferenceAggregateListLeaf(
                        module,
                        api,
                        plan,
                        aggregate,
                        leaf,
                        synthetic,
                        dynamic,
                        runtime,
                        valueWriterType,
                        valueWriterWriteCollectionValue,
                        valueWriterWriteReferenceAggregateCollectionValue);
                    break;
                case DynamicDictionaryKind:
                    CreateReferenceAggregateDictionaryLeaf(
                        module,
                        api,
                        plan,
                        aggregate,
                        leaf,
                        synthetic,
                        dynamic,
                        runtime,
                        valueWriterType,
                        valueWriterWriteCollectionValue,
                        valueWriterWriteReferenceAggregateCollectionValue);
                    break;
                case DynamicSetKind:
                    CreateReferenceAggregateSetLeaf(
                        module,
                        api,
                        plan,
                        aggregate,
                        leaf,
                        synthetic,
                        dynamic,
                        runtime,
                        valueWriterType,
                        valueWriterWriteCollectionValue,
                        valueWriterWriteReferenceAggregateCollectionValue);
                    break;
                default:
                    throw new WeaverException(
                        $"reference aggregate dynamic leaf '{leaf.StorageName}' uses unsupported kind " +
                        $"{dynamic.Kind}.");
            }
        }
        finally
        {
            plan.Type.Fields.Remove(synthetic);
        }
    }

    private static MethodDefinition CreateReferenceAggregateFixedLeafGetter(
        ModuleDefinition module,
        TypeDefinition owner,
        AggregateRootLeaf leaf,
        WovenField scalar,
        ReferenceAggregateRuntimeApi runtime)
    {
        var getter = new MethodDefinition(
            $"<{SafeGeneratedIdentifier(leaf.StorageName)}>k__ReferenceAggregateLeafGet",
            MethodAttributes.Private | MethodAttributes.HideBySig,
            module.ImportReference(leaf.ValueType));
        ILProcessor il = getter.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, checked((int)leaf.FieldId));
        il.Emit(OpCodes.Ldc_I4, scalar.Offset);
        if (scalar.Kind == FieldWeaveKind.SerializedReference)
        {
            il.Emit(OpCodes.Ldstr, leaf.StorageName);
            il.Emit(OpCodes.Call, GenericMethodOver(runtime.ReadReference, leaf.ValueType));
        }
        else
        {
            il.Emit(OpCodes.Ldc_I4, (int)scalar.Tag);
            il.Emit(OpCodes.Call, GenericMethodOver(runtime.ReadFixedValue, leaf.ValueType));
        }
        il.Emit(OpCodes.Ret);
        owner.Methods.Add(getter);
        return getter;
    }

    private static MethodDefinition CreateReferenceAggregateStringLeafGetter(
        ModuleDefinition module,
        TypeDefinition owner,
        AggregateRootLeaf leaf,
        MethodReference readDynamicString)
    {
        var getter = new MethodDefinition(
            $"<{SafeGeneratedIdentifier(leaf.StorageName)}>k__ReferenceAggregateLeafGet",
            MethodAttributes.Private | MethodAttributes.HideBySig,
            module.TypeSystem.String);
        ILProcessor il = getter.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, checked((int)leaf.FieldId));
        il.Emit(OpCodes.Ldstr, leaf.StorageName);
        il.Emit(OpCodes.Call, readDynamicString);
        il.Emit(OpCodes.Ret);
        owner.Methods.Add(getter);
        return getter;
    }

    private static void CreateReferenceAggregateArrayLeaf(
        ModuleDefinition module,
        WeaveApi api,
        ReferenceObjectWeavePlan plan,
        WovenAggregateField aggregate,
        AggregateRootLeaf leaf,
        FieldDefinition synthetic,
        ManifestDynamicField manifest,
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
        ManifestDynamicField manifest,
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
        ManifestDynamicField manifest,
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
        if (manifest.KeyTag != AggregateCollectionTypeTag &&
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
        ManifestDynamicField manifest,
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

    private static void ApplyReferenceAttachmentPlans(
        ModuleDefinition module,
        WeaveApi api,
        IReadOnlyList<ReferenceObjectWeavePlan> plans)
    {
        if (plans.Count == 0)
        {
            return;
        }

        TypeDefinition interfaceDefinition = WeaveApi.ResolveEngineType(
            module,
            AcaciaReferenceObjectFullName,
            out bool interfaceLocal);
        TypeReference interfaceType = interfaceLocal
            ? interfaceDefinition
            : module.ImportReference(interfaceDefinition);
        TypeDefinition attachmentDefinition = WeaveApi.ResolveEngineType(
            module,
            ReferenceAttachmentFullName,
            out bool attachmentLocal);
        TypeReference attachmentType = attachmentLocal
            ? attachmentDefinition
            : module.ImportReference(attachmentDefinition);
        MethodReference bindAttachment = module.ImportReference(
            attachmentDefinition.Methods.Single(method =>
                method.Name == "Bind" && method.Parameters.Count == 5));
        MethodReference invalidateAttachment = module.ImportReference(
            attachmentDefinition.Methods.Single(method =>
                method.Name == "Invalidate" && method.Parameters.Count == 5));

        MethodDefinition interfaceGetter = interfaceDefinition.Methods.Single(method =>
            method.Name == "get_AcaciaReferenceAttachment" && method.Parameters.Count == 0);
        MethodDefinition interfaceBind = interfaceDefinition.Methods.Single(method =>
            method.Name == "BindAcaciaReference" && method.Parameters.Count == 5);
        MethodDefinition interfaceInvalidate = interfaceDefinition.Methods.Single(method =>
            method.Name == "InvalidateAcaciaReference" && method.Parameters.Count == 5);
        MethodDefinition interfaceCapture = interfaceDefinition.Methods.Single(method =>
            method.Name == "CaptureAcaciaReferencePayload" && method.Parameters.Count == 1);
        MethodDefinition interfaceClear = interfaceDefinition.Methods.Single(method =>
            method.Name == "ClearAcaciaReferenceScratch" && method.Parameters.Count == 0);
        TypeDefinition writerDefinition = WeaveApi.ResolveEngineType(
            module,
            ReferencePayloadWriterFullName,
            out bool writerLocal);
        TypeReference writerType = writerLocal
            ? writerDefinition
            : module.ImportReference(writerDefinition);
        MethodReference beginPayload = module.ImportReference(
            writerDefinition.Methods.Single(method =>
                method.Name == "BeginPayload" && method.Parameters.Count == 4));
        MethodReference writeFixedValue = module.ImportReference(
            writerDefinition.Methods.Single(method =>
                method.Name == "WriteFixedValue" && method.HasGenericParameters &&
                method.Parameters.Count == 3));
        MethodReference writeFixedValueBoxed = module.ImportReference(
            writerDefinition.Methods.Single(method =>
                method.Name == "WriteFixedValueBoxed" && !method.HasGenericParameters &&
                method.Parameters.Count == 4));
        MethodReference writeFixedReference = module.ImportReference(
            writerDefinition.Methods.Single(method =>
                method.Name == "WriteFixedReference" && method.Parameters.Count == 2));
        MethodReference isDetached = module.ImportReference(
            attachmentDefinition.Methods.Single(method =>
                method.Name == "get_IsDetached" && method.Parameters.Count == 0));
        TypeDefinition runtimeDefinition = WeaveApi.ResolveEngineType(
            module,
            ReferenceRuntimeFullName,
            out _);
        MethodReference readFixedValue = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "ReadFixedValue" && method.HasGenericParameters &&
                method.Parameters.Count == 4));
        MethodReference writeFixedRuntimeValue = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "WriteFixedValue" && method.HasGenericParameters &&
                method.Parameters.Count == 5));
        MethodReference readFixedBoxed = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "ReadFixedValueBoxed" && !method.HasGenericParameters &&
                method.Parameters.Count == 5));
        MethodReference writeFixedBoxed = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "WriteFixedValueBoxed" && !method.HasGenericParameters &&
                method.Parameters.Count == 6));
        MethodReference readReference = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "ReadReferenceField" && method.HasGenericParameters &&
                method.Parameters.Count == 4));
        MethodReference writeReference = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "WriteReferenceField" && method.HasGenericParameters &&
                method.Parameters.Count == 5));
        MethodReference readDynamicString = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "ReadReferenceObjectDynamicString" &&
                !method.HasGenericParameters && method.Parameters.Count == 3));
        MethodReference writeDynamicString = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "WriteReferenceObjectDynamicString" &&
                !method.HasGenericParameters && method.Parameters.Count == 4));
        MethodReference readArrayLength = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "ReadReferenceObjectArrayLength" &&
                method.HasGenericParameters && method.Parameters.Count == 6));
        MethodReference readArrayElement = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "ReadReferenceObjectArrayElement" &&
                method.HasGenericParameters && method.Parameters.Count == 7));
        MethodReference writeArrayElement = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "WriteReferenceObjectArrayElement" &&
                method.HasGenericParameters && method.Parameters.Count == 8));
        MethodReference writeWholeArray = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "WriteWholeReferenceObjectArray" &&
                method.HasGenericParameters && method.Parameters.Count == 7));
        MethodReference readReferenceAggregateArrayLength = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "ReadReferenceObjectReferenceAggregateArrayLength" &&
                method.HasGenericParameters && method.Parameters.Count == 5));
        MethodReference readReferenceAggregateArrayElement = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "ReadReferenceObjectReferenceAggregateArrayElement" &&
                method.HasGenericParameters && method.Parameters.Count == 6));
        MethodReference writeReferenceAggregateArrayElement = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "WriteReferenceObjectReferenceAggregateArrayElement" &&
                method.HasGenericParameters && method.Parameters.Count == 7));
        MethodReference writeWholeReferenceAggregateArray = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "WriteWholeReferenceObjectReferenceAggregateArray" &&
                method.HasGenericParameters && method.Parameters.Count == 6));
        MethodReference createListView = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "CreateReferenceObjectListView" &&
                method.HasGenericParameters && method.Parameters.Count == 7));
        MethodReference createReferenceAggregateListView = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "CreateReferenceObjectReferenceAggregateListView" &&
                method.HasGenericParameters && method.Parameters.Count == 6));
        MethodReference createDictionaryView = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "CreateReferenceObjectDictionaryView" &&
                method.HasGenericParameters && method.Parameters.Count == 10));
        MethodReference createReferenceAggregateDictionaryValueView = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name ==
                    "CreateReferenceObjectReferenceAggregateDictionaryValueView" &&
                method.HasGenericParameters && method.Parameters.Count == 9));
        MethodReference createSetView = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "CreateReferenceObjectHashSetView" &&
                method.HasGenericParameters && method.Parameters.Count == 7));
        MethodReference createReferenceAggregateSetView = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "CreateReferenceObjectReferenceAggregateHashSetView" &&
                method.HasGenericParameters && method.Parameters.Count == 6));
        MethodReference writeListView = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "WriteReferenceObjectListView" &&
                method.HasGenericParameters && method.Parameters.Count == 4));
        MethodReference writeDictionaryView = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "WriteReferenceObjectDictionaryView" &&
                method.HasGenericParameters && method.Parameters.Count == 4));
        MethodReference writeSetView = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "WriteReferenceObjectHashSetView" &&
                method.HasGenericParameters && method.Parameters.Count == 4));
        MethodReference getDetachedList = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "GetDetachedReferenceObjectList" &&
                method.HasGenericParameters && method.Parameters.Count == 3));
        MethodReference getDetachedDictionary = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "GetDetachedReferenceObjectDictionary" &&
                method.HasGenericParameters && method.Parameters.Count == 3));
        MethodReference getDetachedSet = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "GetDetachedReferenceObjectHashSet" &&
                method.HasGenericParameters && method.Parameters.Count == 3));
        MethodReference clearCollectionScratch = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "ClearReferenceObjectCollectionScratch" &&
                !method.HasGenericParameters && method.Parameters.Count == 1));
        MethodReference beginAggregateWrite = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "BeginReferenceObjectAggregateWrite" &&
                !method.HasGenericParameters && method.Parameters.Count == 1));
        MethodReference commitAggregateWrite = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "CommitReferenceObjectAggregateWrite" &&
                !method.HasGenericParameters && method.Parameters.Count == 2));
        MethodReference writeDynamicList = module.ImportReference(
            writerDefinition.Methods.Single(method =>
                method.Name == "WriteDynamicList" && method.HasGenericParameters &&
                method.Parameters.Count == 4));
        MethodReference writeDynamicArray = module.ImportReference(
            writerDefinition.Methods.Single(method =>
                method.Name == "WriteDynamicArray" && method.HasGenericParameters &&
                method.Parameters.Count == 4));
        MethodReference writePayloadDynamicString = module.ImportReference(
            writerDefinition.Methods.Single(method =>
                method.Name == "WriteDynamicString" && !method.HasGenericParameters &&
                method.Parameters.Count == 3));
        MethodReference writeDynamicDictionary = module.ImportReference(
            writerDefinition.Methods.Single(method =>
                method.Name == "WriteDynamicDictionary" && method.HasGenericParameters &&
                method.Parameters.Count == 5));
        MethodReference writeDynamicSet = module.ImportReference(
            writerDefinition.Methods.Single(method =>
                method.Name == "WriteDynamicSet" && method.HasGenericParameters &&
                method.Parameters.Count == 4));
        TypeDefinition valueWriterDefinition = WeaveApi.ResolveEngineType(
            module,
            "Acacia.Engine.AcaciaReferenceValueWriter",
            out bool valueWriterLocal);
        TypeReference valueWriterType = valueWriterLocal
            ? valueWriterDefinition
            : module.ImportReference(valueWriterDefinition);
        MethodReference valueWriterWriteCollectionValue = module.ImportReference(
            valueWriterDefinition.Methods.Single(method =>
                method.Name == "WriteCollectionValue" && method.HasGenericParameters &&
                method.Parameters.Count == 5));
        MethodReference valueWriterWriteReferenceAggregateCollectionValue =
            module.ImportReference(
                valueWriterDefinition.Methods.Single(method =>
                    method.Name == "WriteReferenceAggregateCollectionValue" &&
                    method.HasGenericParameters && method.Parameters.Count == 4));

        MethodAttributes publicInterfaceMethod =
            MethodAttributes.Public |
            MethodAttributes.Final |
            MethodAttributes.Virtual |
            MethodAttributes.HideBySig |
            MethodAttributes.NewSlot;
        List<ReferenceAttachmentGroup> attachmentGroups = BuildReferenceAttachmentGroups(plans);
        foreach (ReferenceAttachmentGroup group in attachmentGroups)
        {
            var attachmentField = new FieldDefinition(
                ReferenceAttachmentFieldName,
                FieldAttributes.Family,
                attachmentType);
            group.Owner.Fields.Add(attachmentField);
            group.AttachmentField = attachmentField;
            group.Owner.Interfaces.Add(new InterfaceImplementation(interfaceType));
            foreach (ReferenceObjectWeavePlan plan in group.Plans)
                plan.AttachmentField = attachmentField;

            var getter = new MethodDefinition(
                "get_AcaciaReferenceAttachment",
                publicInterfaceMethod | MethodAttributes.SpecialName,
                attachmentType);
            getter.Overrides.Add(module.ImportReference(interfaceGetter));
            ILProcessor getterIl = getter.Body.GetILProcessor();
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldfld, attachmentField);
            getterIl.Emit(OpCodes.Ret);
            group.Owner.Methods.Add(getter);
            group.Owner.Properties.Add(new PropertyDefinition(
                "AcaciaReferenceAttachment",
                PropertyAttributes.None,
                attachmentType)
            {
                GetMethod = getter,
            });

            MethodDefinition bind = CreateAttachmentMutationMethod(
                module,
                group.Owner,
                attachmentField,
                "BindAcaciaReference",
                bindAttachment,
                publicInterfaceMethod);
            bind.Overrides.Add(module.ImportReference(interfaceBind));
            MethodDefinition invalidate = CreateAttachmentMutationMethod(
                module,
                group.Owner,
                attachmentField,
                "InvalidateAcaciaReference",
                invalidateAttachment,
                publicInterfaceMethod);
            invalidate.Overrides.Add(module.ImportReference(interfaceInvalidate));
        }

        CreateReferencePhysicalMembers(
            module,
            api,
            plans,
            isDetached,
            readFixedValue,
            writeFixedRuntimeValue,
            readFixedBoxed,
            writeFixedBoxed,
            readReference,
            writeReference,
            readDynamicString,
            writeDynamicString,
            readArrayLength,
            readArrayElement,
            writeArrayElement,
            writeWholeArray,
            readReferenceAggregateArrayLength,
            readReferenceAggregateArrayElement,
            writeReferenceAggregateArrayElement,
            writeWholeReferenceAggregateArray,
            createListView,
            createReferenceAggregateListView,
            createDictionaryView,
            createReferenceAggregateDictionaryValueView,
            createSetView,
            createReferenceAggregateSetView,
            writeListView,
            writeDictionaryView,
            writeSetView,
            runtimeDefinition,
            beginAggregateWrite,
            commitAggregateWrite,
            writerType,
            writeFixedValue,
            writeFixedReference,
            writePayloadDynamicString,
            writeDynamicArray,
            writeDynamicList,
            writeDynamicDictionary,
            writeDynamicSet,
            valueWriterType,
            valueWriterWriteCollectionValue,
            valueWriterWriteReferenceAggregateCollectionValue);

        foreach (ReferenceObjectWeavePlan plan in plans)
        {
            MethodDefinition capture = CreateReferenceCaptureMethod(
                module,
                plan,
                $"<Capture_{plan.Manifest.TypeId:X16}>k__AcaciaReferencePayload",
                writerType,
                beginPayload,
                writeFixedValue,
                writeFixedValueBoxed,
                writeFixedReference,
                writePayloadDynamicString,
                writeDynamicArray,
                getDetachedList,
                getDetachedDictionary,
                getDetachedSet,
                writeDynamicList,
                writeDynamicDictionary,
                writeDynamicSet,
                MethodAttributes.Assembly | MethodAttributes.HideBySig);
            MethodDefinition clear = CreateReferenceClearHelper(
                module,
                plan,
                clearCollectionScratch);
            ReferenceAttachmentGroup group = attachmentGroups.Single(candidate =>
                candidate.Plans.Contains(plan));
            if (group.Plans.Count == 1)
            {
                capture.Name = "CaptureAcaciaReferencePayload";
                capture.Attributes = publicInterfaceMethod;
                capture.Overrides.Add(module.ImportReference(interfaceCapture));
                clear.Name = "ClearAcaciaReferenceScratch";
                clear.Attributes = publicInterfaceMethod;
                clear.Overrides.Add(module.ImportReference(interfaceClear));
            }
        }
        foreach (ReferenceAttachmentGroup group in attachmentGroups)
        {
            if (group.Plans.Count == 1)
                continue;
            MethodDefinition capture = CreateReferencePlanDispatcher(
                module,
                group,
                "CaptureAcaciaReferencePayload",
                writerType,
                publicInterfaceMethod,
                plan => plan.CapturePayload);
            capture.Overrides.Add(module.ImportReference(interfaceCapture));
            MethodDefinition clear = CreateReferencePlanDispatcher(
                module,
                group,
                "ClearAcaciaReferenceScratch",
                parameterType: null,
                publicInterfaceMethod,
                plan => plan.ClearScratch);
            clear.Overrides.Add(module.ImportReference(interfaceClear));
        }
    }

    private static void CreateReferencePhysicalMembers(
        ModuleDefinition module,
        WeaveApi api,
        IReadOnlyList<ReferenceObjectWeavePlan> plans,
        MethodReference isDetached,
        MethodReference readFixedValue,
        MethodReference writeFixedValue,
        MethodReference readFixedBoxed,
        MethodReference writeFixedBoxed,
        MethodReference readReference,
        MethodReference writeReference,
        MethodReference readDynamicString,
        MethodReference writeDynamicString,
        MethodReference readArrayLength,
        MethodReference readArrayElement,
        MethodReference writeArrayElement,
        MethodReference writeWholeArray,
        MethodReference readReferenceAggregateArrayLength,
        MethodReference readReferenceAggregateArrayElement,
        MethodReference writeReferenceAggregateArrayElement,
        MethodReference writeWholeReferenceAggregateArray,
        MethodReference createListView,
        MethodReference createReferenceAggregateListView,
        MethodReference createDictionaryView,
        MethodReference createReferenceAggregateDictionaryValueView,
        MethodReference createSetView,
        MethodReference createReferenceAggregateSetView,
        MethodReference writeListView,
        MethodReference writeDictionaryView,
        MethodReference writeSetView,
        TypeDefinition runtimeDefinition,
        MethodReference beginAggregateWrite,
        MethodReference commitAggregateWrite,
        TypeReference writerType,
        MethodReference writePayloadFixedValue,
        MethodReference writeFixedReference,
        MethodReference writePayloadDynamicString,
        MethodReference writeDynamicArray,
        MethodReference writeDynamicList,
        MethodReference writeDynamicDictionary,
        MethodReference writeDynamicSet,
        TypeReference valueWriterType,
        MethodReference valueWriterWriteCollectionValue,
        MethodReference valueWriterWriteReferenceAggregateCollectionValue)
    {
        foreach (IGrouping<FieldDefinition, (ReferenceObjectWeavePlan Plan, ReferenceScratchFieldPlan Field)>
                 group in plans.SelectMany(plan => plan.Fields.Select(field => (plan, field)))
                     .GroupBy(item => item.field.Woven.Field))
        {
            CreateReferenceScratchPropertyVariants(
                module,
                group.Select(item => (item.Plan, item.Field)).ToList(),
                isDetached,
                readFixedValue,
                writeFixedValue,
                readFixedBoxed,
                writeFixedBoxed,
                readReference,
                writeReference);
        }

        foreach (IGrouping<FieldDefinition, (ReferenceObjectWeavePlan Plan, ReferenceDynamicStringFieldPlan Field)>
                 group in plans.SelectMany(plan => plan.DynamicStrings.Select(field => (plan, field)))
                     .GroupBy(item => item.field.Woven.Field))
        {
            (ReferenceObjectWeavePlan Plan, ReferenceDynamicStringFieldPlan Field) first = group.First();
            CreateReferenceDynamicStringProperty(
                module,
                first.Plan,
                first.Field,
                isDetached,
                readDynamicString,
                writeDynamicString);
            foreach ((ReferenceObjectWeavePlan _, ReferenceDynamicStringFieldPlan duplicate) in group.Skip(1))
            {
                duplicate.Woven.Getter = first.Field.Woven.Getter;
                duplicate.Woven.Setter = first.Field.Woven.Setter;
            }
        }

        var arrays = new Dictionary<FieldDefinition, ReferenceArrayFieldPlan>();
        var lists = new Dictionary<FieldDefinition, ReferenceListFieldPlan>();
        var dictionaries = new Dictionary<FieldDefinition, ReferenceDictionaryFieldPlan>();
        var sets = new Dictionary<FieldDefinition, ReferenceSetFieldPlan>();
        var aggregates = new HashSet<FieldDefinition>();
        foreach (ReferenceObjectWeavePlan plan in plans)
        {
            var newArrays = new List<ReferenceArrayFieldPlan>();
            foreach (ReferenceArrayFieldPlan field in plan.Arrays)
            {
                if (arrays.TryGetValue(field.Woven.Field, out ReferenceArrayFieldPlan? canonical))
                {
                    CopyReferenceArrayPlan(canonical, field);
                }
                else
                {
                    arrays.Add(field.Woven.Field, field);
                    newArrays.Add(field);
                }
            }
            var newLists = new List<ReferenceListFieldPlan>();
            foreach (ReferenceListFieldPlan field in plan.Lists)
            {
                if (lists.TryGetValue(field.Woven.Field, out ReferenceListFieldPlan? canonical))
                    CopyReferenceListPlan(canonical, field);
                else
                {
                    lists.Add(field.Woven.Field, field);
                    newLists.Add(field);
                }
            }
            var newDictionaries = new List<ReferenceDictionaryFieldPlan>();
            foreach (ReferenceDictionaryFieldPlan field in plan.Dictionaries)
            {
                if (dictionaries.TryGetValue(
                        field.Woven.Field,
                        out ReferenceDictionaryFieldPlan? canonical))
                {
                    CopyReferenceDictionaryPlan(canonical, field);
                }
                else
                {
                    dictionaries.Add(field.Woven.Field, field);
                    newDictionaries.Add(field);
                }
            }
            var newSets = new List<ReferenceSetFieldPlan>();
            foreach (ReferenceSetFieldPlan field in plan.Sets)
            {
                if (sets.TryGetValue(field.Woven.Field, out ReferenceSetFieldPlan? canonical))
                    CopyReferenceSetPlan(canonical, field);
                else
                {
                    sets.Add(field.Woven.Field, field);
                    newSets.Add(field);
                }
            }
            List<WovenAggregateField> newAggregates = plan.Aggregates
                .Where(aggregate => aggregates.Add(aggregate.Field))
                .ToList();
            var physical = new ReferenceObjectWeavePlan(
                plan.Type,
                plan.ClosedType,
                plan.Manifest,
                Array.Empty<ReferenceScratchFieldPlan>(),
                Array.Empty<ReferenceDynamicStringFieldPlan>(),
                newArrays,
                newLists,
                newDictionaries,
                newSets,
                Array.Empty<WovenAggregateField>())
            {
                AttachmentField = plan.AttachmentField,
            };
            CreateReferenceCollectionForwarders(
                module,
                api,
                physical,
                isDetached,
                readArrayLength,
                readArrayElement,
                writeArrayElement,
                writeWholeArray,
                readReferenceAggregateArrayLength,
                readReferenceAggregateArrayElement,
                writeReferenceAggregateArrayElement,
                writeWholeReferenceAggregateArray,
                createListView,
                createReferenceAggregateListView,
                createDictionaryView,
                createReferenceAggregateDictionaryValueView,
                createSetView,
                createReferenceAggregateSetView,
                writeListView,
                writeDictionaryView,
                writeSetView,
                valueWriterType,
                valueWriterWriteCollectionValue,
                valueWriterWriteReferenceAggregateCollectionValue);
            foreach (WovenAggregateField aggregate in newAggregates)
            {
                var aggregatePhysical = new ReferenceObjectWeavePlan(
                    aggregate.DeclaringType,
                    aggregate.DeclaringType,
                    plan.Manifest,
                    Array.Empty<ReferenceScratchFieldPlan>(),
                    Array.Empty<ReferenceDynamicStringFieldPlan>(),
                    Array.Empty<ReferenceArrayFieldPlan>(),
                    Array.Empty<ReferenceListFieldPlan>(),
                    Array.Empty<ReferenceDictionaryFieldPlan>(),
                    Array.Empty<ReferenceSetFieldPlan>(),
                    new[] { aggregate })
                {
                    AttachmentField = plan.AttachmentField,
                };
                CreateReferenceAggregateFields(
                    module,
                    api,
                    aggregatePhysical,
                    isDetached,
                    runtimeDefinition,
                    beginAggregateWrite,
                    commitAggregateWrite,
                    writerType,
                    writePayloadFixedValue,
                    writeFixedReference,
                    writePayloadDynamicString,
                    writeDynamicArray,
                    writeDynamicList,
                    writeDynamicDictionary,
                    writeDynamicSet,
                    valueWriterType,
                    valueWriterWriteCollectionValue,
                    valueWriterWriteReferenceAggregateCollectionValue);
            }
        }
    }

    private static void CopyReferenceArrayPlan(
        ReferenceArrayFieldPlan source,
        ReferenceArrayFieldPlan destination)
    {
        destination.Woven.Getter = source.Woven.Getter;
        destination.Woven.Setter = source.Woven.Setter;
        destination.Woven.Length = source.Woven.Length;
        destination.Woven.SetAll = source.Woven.SetAll;
        destination.ValueEncoder = source.ValueEncoder;
    }

    private static void CopyReferenceListPlan(
        ReferenceListFieldPlan source,
        ReferenceListFieldPlan destination)
    {
        destination.Woven.ShimCache = source.Woven.ShimCache;
        destination.Woven.ShimGetter = source.Woven.ShimGetter;
        destination.Woven.SetAll = source.Woven.SetAll;
        destination.ValueEncoder = source.ValueEncoder;
    }

    private static void CopyReferenceDictionaryPlan(
        ReferenceDictionaryFieldPlan source,
        ReferenceDictionaryFieldPlan destination)
    {
        destination.Woven.ShimCache = source.Woven.ShimCache;
        destination.Woven.ShimGetter = source.Woven.ShimGetter;
        destination.Woven.SetAll = source.Woven.SetAll;
        destination.KeyValueEncoder = source.KeyValueEncoder;
        destination.ValueEncoder = source.ValueEncoder;
    }

    private static void CopyReferenceSetPlan(
        ReferenceSetFieldPlan source,
        ReferenceSetFieldPlan destination)
    {
        destination.Woven.ShimCache = source.Woven.ShimCache;
        destination.Woven.ShimGetter = source.Woven.ShimGetter;
        destination.Woven.SetAll = source.Woven.SetAll;
        destination.ValueEncoder = source.ValueEncoder;
    }

    private static List<ReferenceAttachmentGroup> BuildReferenceAttachmentGroups(
        IReadOnlyList<ReferenceObjectWeavePlan> plans)
    {
        var byOwner = new Dictionary<TypeDefinition, ReferenceAttachmentGroup>();
        foreach (ReferenceObjectWeavePlan plan in plans.OrderBy(
                     candidate => candidate.Manifest.FullName,
                     StringComparer.Ordinal))
        {
            TypeDefinition owner = plan.Type;
            while (owner.BaseType is not null)
            {
                TypeDefinition? candidate = SafeResolve(owner.BaseType);
                if (candidate is null || candidate.Module != owner.Module ||
                    candidate.FullName == "System.Object")
                {
                    break;
                }
                owner = candidate;
            }
            if (!byOwner.TryGetValue(owner, out ReferenceAttachmentGroup? group))
            {
                group = new ReferenceAttachmentGroup(owner);
                byOwner.Add(owner, group);
            }
            group.Plans.Add(plan);
        }
        return byOwner.Values.OrderBy(
            group => group.Owner.FullName,
            StringComparer.Ordinal).ToList();
    }

    private static MethodDefinition CreateReferenceClearHelper(
        ModuleDefinition module,
        ReferenceObjectWeavePlan plan,
        MethodReference clearCollectionScratch)
    {
        var method = new MethodDefinition(
            $"<Clear_{plan.Manifest.TypeId:X16}>k__AcaciaReferenceScratch",
            MethodAttributes.Assembly | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        ILProcessor il = method.Body.GetILProcessor();
        foreach (FieldDefinition field in plan.Fields
                     .Select(item => item.Woven.Field)
                     .Concat(plan.CollectionScratchFields())
                     .Concat(plan.CollectionCacheFields())
                     .Distinct())
        {
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldflda, field);
            il.Emit(OpCodes.Initobj, field.FieldType);
        }
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Call, clearCollectionScratch);
        il.Emit(OpCodes.Ret);
        plan.Type.Methods.Add(method);
        plan.ClearScratch = method;
        return method;
    }

    private static MethodDefinition CreateReferencePlanDispatcher(
        ModuleDefinition module,
        ReferenceAttachmentGroup group,
        string name,
        TypeReference? parameterType,
        MethodAttributes attributes,
        Func<ReferenceObjectWeavePlan, MethodDefinition> selectTarget)
    {
        var method = new MethodDefinition(name, attributes, module.TypeSystem.Void);
        if (parameterType is not null)
        {
            method.Parameters.Add(new ParameterDefinition(
                "writer",
                ParameterAttributes.None,
                parameterType));
        }
        MethodReference getType = module.ImportReference(
            typeof(object).GetMethod(nameof(object.GetType), Type.EmptyTypes)!);
        MethodReference getTypeFromHandle = module.ImportReference(
            typeof(Type).GetMethod(
                nameof(Type.GetTypeFromHandle),
                new[] { typeof(RuntimeTypeHandle) })!);
        ILProcessor il = method.Body.GetILProcessor();
        foreach (ReferenceObjectWeavePlan plan in group.Plans.OrderBy(
                     candidate => candidate.Manifest.FullName,
                     StringComparer.Ordinal))
        {
            Instruction next = il.Create(OpCodes.Nop);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Callvirt, getType);
            il.Emit(OpCodes.Ldtoken, plan.ClosedType);
            il.Emit(OpCodes.Call, getTypeFromHandle);
            il.Emit(OpCodes.Ceq);
            il.Emit(OpCodes.Brfalse, next);
            MethodDefinition target = selectTarget(plan);
            il.Emit(OpCodes.Ldarg_0);
            if (!ReferenceEquals(target.DeclaringType, group.Owner))
                il.Emit(OpCodes.Castclass, plan.ClosedType);
            if (parameterType is not null)
                il.Emit(OpCodes.Ldarg_1);
            il.Emit(
                OpCodes.Call,
                CloseReferencePlanMethod(module, target, plan.ClosedType));
            il.Emit(OpCodes.Ret);
            il.Append(next);
        }
        il.Emit(OpCodes.Ldstr,
            $"runtime type is not one of the closed reference layouts woven for '{group.Owner.FullName}'.");
        il.Emit(OpCodes.Newobj, module.ImportReference(
            typeof(InvalidOperationException).GetConstructor(new[] { typeof(string) })!));
        il.Emit(OpCodes.Throw);
        group.Owner.Methods.Add(method);
        return method;
    }

    private static MethodReference CloseReferencePlanMethod(
        ModuleDefinition module,
        MethodDefinition method,
        TypeReference closedDeclaringType)
    {
        if (!method.DeclaringType.HasGenericParameters)
            return method;
        if (SafeResolve(closedDeclaringType) != method.DeclaringType)
            return method;
        GenericInstanceType? context = closedDeclaringType as GenericInstanceType;
        var closed = new MethodReference(
            method.Name,
            module.ImportReference(InflateTypeReference(method.ReturnType, context)),
            module.ImportReference(closedDeclaringType))
        {
            HasThis = method.HasThis,
            ExplicitThis = method.ExplicitThis,
            CallingConvention = method.CallingConvention,
        };
        foreach (ParameterDefinition parameter in method.Parameters)
        {
            closed.Parameters.Add(new ParameterDefinition(
                parameter.Name,
                parameter.Attributes,
                module.ImportReference(InflateTypeReference(parameter.ParameterType, context))));
        }
        return closed;
    }

    private sealed class ReferenceAttachmentGroup
    {
        internal ReferenceAttachmentGroup(TypeDefinition owner)
        {
            Owner = owner;
        }

        internal TypeDefinition Owner { get; }
        internal List<ReferenceObjectWeavePlan> Plans { get; } = new();
        internal FieldDefinition AttachmentField { get; set; } = null!;
    }

    private static void CreateReferenceCollectionForwarders(
        ModuleDefinition module,
        WeaveApi api,
        ReferenceObjectWeavePlan plan,
        MethodReference isDetached,
        MethodReference readArrayLength,
        MethodReference readArrayElement,
        MethodReference writeArrayElement,
        MethodReference writeWholeArray,
        MethodReference readReferenceAggregateArrayLength,
        MethodReference readReferenceAggregateArrayElement,
        MethodReference writeReferenceAggregateArrayElement,
        MethodReference writeWholeReferenceAggregateArray,
        MethodReference createListView,
        MethodReference createReferenceAggregateListView,
        MethodReference createDictionaryView,
        MethodReference createReferenceAggregateDictionaryValueView,
        MethodReference createSetView,
        MethodReference createReferenceAggregateSetView,
        MethodReference writeListView,
        MethodReference writeDictionaryView,
        MethodReference writeSetView,
        TypeReference valueWriterType,
        MethodReference valueWriterWriteCollectionValue,
        MethodReference valueWriterWriteReferenceAggregateCollectionValue)
    {
        foreach (ReferenceArrayFieldPlan fieldPlan in plan.Arrays)
        {
            WovenArrayField woven = fieldPlan.Woven;
            TypeDefinition physicalOwner = woven.DeclaringType;
            if (woven.AggregateCodec is not null)
            {
                CreateAggregateRoleCodecMethods(
                    module, api, physicalOwner, woven.AggregateCodec);
            }
            string memberName = PrepareReferenceCollectionScratch(woven.Field);
            MethodAttributes visibility = AccessorVisibility(woven.Field);
            bool referenceAggregate =
                woven.AggregateCodec?.ContainsSerializedReferences == true;
            MethodReference readLength = GenericMethodOver(
                referenceAggregate
                    ? readReferenceAggregateArrayLength
                    : readArrayLength,
                woven.ElementType);
            MethodReference readElement = GenericMethodOver(
                referenceAggregate
                    ? readReferenceAggregateArrayElement
                    : readArrayElement,
                woven.ElementType);
            MethodReference writeElement = GenericMethodOver(
                referenceAggregate
                    ? writeReferenceAggregateArrayElement
                    : writeArrayElement,
                woven.ElementType);
            MethodReference replaceWhole = GenericMethodOver(
                referenceAggregate
                    ? writeWholeReferenceAggregateArray
                    : writeWholeArray,
                woven.ElementType);

            var getter = new MethodDefinition(
                $"<{memberName}>k__ReferenceArrayGet",
                visibility | MethodAttributes.HideBySig,
                woven.ElementType);
            getter.Parameters.Add(new ParameterDefinition(
                "index", ParameterAttributes.None, module.TypeSystem.Int32));
            ILProcessor getterIl = getter.Body.GetILProcessor();
            Instruction attachedGet = getterIl.Create(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldflda, plan.AttachmentField);
            getterIl.Emit(OpCodes.Call, isDetached);
            getterIl.Emit(OpCodes.Brfalse, attachedGet);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldfld, woven.Field);
            getterIl.Emit(OpCodes.Ldarg_1);
            getterIl.Emit(OpCodes.Ldelem_Any, woven.ElementType);
            getterIl.Emit(OpCodes.Ret);
            getterIl.Append(attachedGet);
            getterIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            getterIl.Emit(OpCodes.Ldstr, fieldPlan.Manifest.Name);
            getterIl.Emit(OpCodes.Ldarg_1);
            if (referenceAggregate)
            {
                EmitReferenceAggregateCodecDelegates(
                    module,
                    getterIl,
                    woven.AggregateCodec!,
                    woven.ElementType);
            }
            else
            {
                getterIl.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
                EmitOptionalAggregateCodecDelegates(
                    module, getterIl, woven.AggregateCodec, woven.ElementType);
            }
            getterIl.Emit(OpCodes.Call, readElement);
            getterIl.Emit(OpCodes.Ret);
            physicalOwner.Methods.Add(getter);
            woven.Getter = getter;

            var setter = new MethodDefinition(
                $"<{memberName}>k__ReferenceArraySet",
                visibility | MethodAttributes.HideBySig,
                module.TypeSystem.Void);
            setter.Parameters.Add(new ParameterDefinition(
                "index", ParameterAttributes.None, module.TypeSystem.Int32));
            setter.Parameters.Add(new ParameterDefinition(
                "value", ParameterAttributes.None, woven.ElementType));
            ILProcessor setterIl = setter.Body.GetILProcessor();
            Instruction attachedSet = setterIl.Create(OpCodes.Ldarg_0);
            setterIl.Emit(OpCodes.Ldarg_0);
            setterIl.Emit(OpCodes.Ldflda, plan.AttachmentField);
            setterIl.Emit(OpCodes.Call, isDetached);
            setterIl.Emit(OpCodes.Brfalse, attachedSet);
            setterIl.Emit(OpCodes.Ldarg_0);
            setterIl.Emit(OpCodes.Ldfld, woven.Field);
            setterIl.Emit(OpCodes.Ldarg_1);
            setterIl.Emit(OpCodes.Ldarg_2);
            setterIl.Emit(OpCodes.Stelem_Any, woven.ElementType);
            setterIl.Emit(OpCodes.Ret);
            setterIl.Append(attachedSet);
            setterIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            setterIl.Emit(OpCodes.Ldstr, fieldPlan.Manifest.Name);
            setterIl.Emit(OpCodes.Ldarg_1);
            setterIl.Emit(OpCodes.Ldarg_2);
            if (referenceAggregate)
            {
                EmitReferenceAggregateCodecDelegates(
                    module,
                    setterIl,
                    woven.AggregateCodec!,
                    woven.ElementType);
            }
            else
            {
                setterIl.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
                EmitOptionalAggregateCodecDelegates(
                    module, setterIl, woven.AggregateCodec, woven.ElementType);
            }
            setterIl.Emit(OpCodes.Call, writeElement);
            setterIl.Emit(OpCodes.Ret);
            physicalOwner.Methods.Add(setter);
            woven.Setter = setter;

            var length = new MethodDefinition(
                $"<{memberName}>k__ReferenceArrayLength",
                visibility | MethodAttributes.HideBySig,
                module.TypeSystem.Int32);
            ILProcessor lengthIl = length.Body.GetILProcessor();
            Instruction attachedLength = lengthIl.Create(OpCodes.Ldarg_0);
            lengthIl.Emit(OpCodes.Ldarg_0);
            lengthIl.Emit(OpCodes.Ldflda, plan.AttachmentField);
            lengthIl.Emit(OpCodes.Call, isDetached);
            lengthIl.Emit(OpCodes.Brfalse, attachedLength);
            lengthIl.Emit(OpCodes.Ldarg_0);
            lengthIl.Emit(OpCodes.Ldfld, woven.Field);
            lengthIl.Emit(OpCodes.Ldlen);
            lengthIl.Emit(OpCodes.Conv_I4);
            lengthIl.Emit(OpCodes.Ret);
            lengthIl.Append(attachedLength);
            lengthIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            lengthIl.Emit(OpCodes.Ldstr, fieldPlan.Manifest.Name);
            if (referenceAggregate)
            {
                EmitReferenceAggregateCodecDelegates(
                    module,
                    lengthIl,
                    woven.AggregateCodec!,
                    woven.ElementType);
            }
            else
            {
                lengthIl.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
                EmitOptionalAggregateCodecDelegates(
                    module, lengthIl, woven.AggregateCodec, woven.ElementType);
            }
            lengthIl.Emit(OpCodes.Call, readLength);
            lengthIl.Emit(OpCodes.Ret);
            physicalOwner.Methods.Add(length);
            woven.Length = length;

            var setAll = new MethodDefinition(
                $"<{memberName}>k__ReferenceArraySetAll",
                visibility | MethodAttributes.HideBySig,
                module.TypeSystem.Void);
            setAll.Parameters.Add(new ParameterDefinition(
                "value", ParameterAttributes.None, woven.Field.FieldType));
            ILProcessor setAllIl = setAll.Body.GetILProcessor();
            Instruction attachedReplace = setAllIl.Create(OpCodes.Ldarg_0);
            setAllIl.Emit(OpCodes.Ldarg_0);
            setAllIl.Emit(OpCodes.Ldflda, plan.AttachmentField);
            setAllIl.Emit(OpCodes.Call, isDetached);
            setAllIl.Emit(OpCodes.Brfalse, attachedReplace);
            setAllIl.Emit(OpCodes.Ldarg_0);
            setAllIl.Emit(OpCodes.Ldarg_1);
            setAllIl.Emit(OpCodes.Stfld, woven.Field);
            setAllIl.Emit(OpCodes.Ret);
            setAllIl.Append(attachedReplace);
            setAllIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            setAllIl.Emit(OpCodes.Ldstr, fieldPlan.Manifest.Name);
            setAllIl.Emit(OpCodes.Ldarg_1);
            if (referenceAggregate)
            {
                EmitReferenceAggregateCodecDelegates(
                    module,
                    setAllIl,
                    woven.AggregateCodec!,
                    woven.ElementType);
            }
            else
            {
                setAllIl.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
                EmitOptionalAggregateCodecDelegates(
                    module, setAllIl, woven.AggregateCodec, woven.ElementType);
            }
            setAllIl.Emit(OpCodes.Call, replaceWhole);
            setAllIl.Emit(OpCodes.Ret);
            physicalOwner.Methods.Add(setAll);
            woven.SetAll = setAll;

            fieldPlan.ValueEncoder = CreateReferenceRoleValueEncoder(
                module,
                physicalOwner,
                memberName,
                woven.ElementType,
                woven.ElementTag,
                woven.AggregateCodec,
                isHashRole: false,
                valueWriterType,
                valueWriterWriteCollectionValue,
                valueWriterWriteReferenceAggregateCollectionValue);
        }

        foreach (ReferenceListFieldPlan fieldPlan in plan.Lists)
        {
            WovenListField woven = fieldPlan.Woven;
            TypeDefinition physicalOwner = woven.DeclaringType;
            if (woven.AggregateCodec is not null)
            {
                CreateAggregateRoleCodecMethods(
                    module, api, physicalOwner, woven.AggregateCodec);
            }
            string memberName = PrepareReferenceCollectionScratch(woven.Field);
            MethodAttributes visibility = AccessorVisibility(woven.Field);
            bool referenceAggregate =
                woven.AggregateCodec?.ContainsSerializedReferences == true;
            GenericInstanceType viewType = MakeClosedType(
                module, api.AcaciaScriptListDef, woven.ElementType);
            var cache = new FieldDefinition(
                $"<{memberName}>k__ReferenceListViewCache",
                FieldAttributes.Family | FieldAttributes.NotSerialized,
                viewType);
            physicalOwner.Fields.Add(cache);
            woven.ShimCache = cache;

            var getter = new MethodDefinition(
                $"<{memberName}>k__ReferenceListView",
                visibility | MethodAttributes.HideBySig,
                viewType);
            ILProcessor getterIl = getter.Body.GetILProcessor();
            Instruction reload = getterIl.Create(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldfld, cache);
            getterIl.Emit(OpCodes.Brtrue, reload);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            getterIl.Emit(OpCodes.Ldstr, fieldPlan.Manifest.Name);
            if (referenceAggregate)
            {
                EmitReferenceAggregateCodecDelegates(
                    module,
                    getterIl,
                    woven.AggregateCodec!,
                    woven.ElementType);
            }
            else
            {
                getterIl.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
                EmitOptionalAggregateCodecDelegates(
                    module, getterIl, woven.AggregateCodec, woven.ElementType);
            }
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldfld, woven.Field);
            getterIl.Emit(
                OpCodes.Call,
                GenericMethodOver(
                    referenceAggregate
                        ? createReferenceAggregateListView
                        : createListView,
                    woven.ElementType));
            getterIl.Emit(OpCodes.Stfld, cache);
            getterIl.Append(reload);
            getterIl.Emit(OpCodes.Ldfld, cache);
            getterIl.Emit(OpCodes.Ret);
            physicalOwner.Methods.Add(getter);
            woven.ShimGetter = getter;

            var setAll = new MethodDefinition(
                $"<{memberName}>k__ReferenceListSetAll",
                visibility | MethodAttributes.HideBySig,
                module.TypeSystem.Void);
            setAll.Parameters.Add(new ParameterDefinition(
                "value", ParameterAttributes.None, woven.Field.FieldType));
            ILProcessor setAllIl = setAll.Body.GetILProcessor();
            setAllIl.Emit(OpCodes.Ldarg_0);
            setAllIl.Emit(OpCodes.Ldstr, fieldPlan.Manifest.Name);
            setAllIl.Emit(OpCodes.Ldarg_0);
            setAllIl.Emit(OpCodes.Call, getter);
            setAllIl.Emit(OpCodes.Ldarg_1);
            setAllIl.Emit(
                OpCodes.Call,
                GenericMethodOver(writeListView, woven.ElementType));
            setAllIl.Emit(OpCodes.Ret);
            physicalOwner.Methods.Add(setAll);
            woven.SetAll = setAll;

            fieldPlan.ValueEncoder = CreateReferenceRoleValueEncoder(
                module,
                physicalOwner,
                memberName,
                woven.ElementType,
                woven.ElementTag,
                woven.AggregateCodec,
                isHashRole: false,
                valueWriterType,
                valueWriterWriteCollectionValue,
                valueWriterWriteReferenceAggregateCollectionValue);
        }

        foreach (ReferenceDictionaryFieldPlan fieldPlan in plan.Dictionaries)
        {
            WovenDictionaryField woven = fieldPlan.Woven;
            TypeDefinition physicalOwner = woven.DeclaringType;
            if (woven.KeyAggregateCodec is not null)
            {
                CreateAggregateRoleCodecMethods(
                    module, api, physicalOwner, woven.KeyAggregateCodec);
            }
            if (woven.ValueAggregateCodec is not null)
            {
                CreateAggregateRoleCodecMethods(
                    module, api, physicalOwner, woven.ValueAggregateCodec);
            }
            string memberName = PrepareReferenceCollectionScratch(woven.Field);
            MethodAttributes visibility = AccessorVisibility(woven.Field);
            bool referenceAggregate =
                woven.ValueAggregateCodec?.ContainsSerializedReferences == true;
            GenericInstanceType viewType = MakeClosedType(
                module,
                api.AcaciaScriptDictionaryDef,
                woven.KeyType,
                woven.ValueType);
            var cache = new FieldDefinition(
                $"<{memberName}>k__ReferenceDictionaryViewCache",
                FieldAttributes.Family | FieldAttributes.NotSerialized,
                viewType);
            physicalOwner.Fields.Add(cache);
            woven.ShimCache = cache;

            var getter = new MethodDefinition(
                $"<{memberName}>k__ReferenceDictionaryView",
                visibility | MethodAttributes.HideBySig,
                viewType);
            ILProcessor getterIl = getter.Body.GetILProcessor();
            Instruction reload = getterIl.Create(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldfld, cache);
            getterIl.Emit(OpCodes.Brtrue, reload);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            getterIl.Emit(OpCodes.Ldstr, fieldPlan.Manifest.Name);
            getterIl.Emit(OpCodes.Ldc_I4, (int)woven.KeyTag);
            if (referenceAggregate)
            {
                EmitOptionalAggregateCodecDelegates(
                    module, getterIl, woven.KeyAggregateCodec, woven.KeyType);
                EmitReferenceAggregateCodecDelegates(
                    module,
                    getterIl,
                    woven.ValueAggregateCodec!,
                    woven.ValueType);
            }
            else
            {
                getterIl.Emit(OpCodes.Ldc_I4, (int)woven.ValueTag);
                EmitOptionalAggregateCodecDelegates(
                    module, getterIl, woven.KeyAggregateCodec, woven.KeyType);
                EmitOptionalAggregateCodecDelegates(
                    module, getterIl, woven.ValueAggregateCodec, woven.ValueType);
            }
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldfld, woven.Field);
            getterIl.Emit(
                OpCodes.Call,
                GenericMethodOver(
                    referenceAggregate
                        ? createReferenceAggregateDictionaryValueView
                        : createDictionaryView,
                    woven.KeyType,
                    woven.ValueType));
            getterIl.Emit(OpCodes.Stfld, cache);
            getterIl.Append(reload);
            getterIl.Emit(OpCodes.Ldfld, cache);
            getterIl.Emit(OpCodes.Ret);
            physicalOwner.Methods.Add(getter);
            woven.ShimGetter = getter;

            var setAll = new MethodDefinition(
                $"<{memberName}>k__ReferenceDictionarySetAll",
                visibility | MethodAttributes.HideBySig,
                module.TypeSystem.Void);
            setAll.Parameters.Add(new ParameterDefinition(
                "value", ParameterAttributes.None, woven.Field.FieldType));
            ILProcessor setAllIl = setAll.Body.GetILProcessor();
            setAllIl.Emit(OpCodes.Ldarg_0);
            setAllIl.Emit(OpCodes.Ldstr, fieldPlan.Manifest.Name);
            setAllIl.Emit(OpCodes.Ldarg_0);
            setAllIl.Emit(OpCodes.Call, getter);
            setAllIl.Emit(OpCodes.Ldarg_1);
            setAllIl.Emit(
                OpCodes.Call,
                GenericMethodOver(
                    writeDictionaryView, woven.KeyType, woven.ValueType));
            setAllIl.Emit(OpCodes.Ret);
            physicalOwner.Methods.Add(setAll);
            woven.SetAll = setAll;

            fieldPlan.KeyValueEncoder = CreateReferenceRoleValueEncoder(
                module,
                physicalOwner,
                memberName,
                woven.KeyType,
                woven.KeyTag,
                woven.KeyAggregateCodec,
                isHashRole: true,
                valueWriterType,
                valueWriterWriteCollectionValue,
                valueWriterWriteReferenceAggregateCollectionValue);
            fieldPlan.ValueEncoder = CreateReferenceRoleValueEncoder(
                module,
                physicalOwner,
                memberName + "Value",
                woven.ValueType,
                woven.ValueTag,
                woven.ValueAggregateCodec,
                isHashRole: false,
                valueWriterType,
                valueWriterWriteCollectionValue,
                valueWriterWriteReferenceAggregateCollectionValue);
        }

        foreach (ReferenceSetFieldPlan fieldPlan in plan.Sets)
        {
            WovenSetField woven = fieldPlan.Woven;
            TypeDefinition physicalOwner = woven.DeclaringType;
            if (woven.AggregateCodec is not null)
            {
                CreateAggregateRoleCodecMethods(
                    module, api, physicalOwner, woven.AggregateCodec);
            }
            string memberName = PrepareReferenceCollectionScratch(woven.Field);
            MethodAttributes visibility = AccessorVisibility(woven.Field);
            bool referenceAggregate =
                woven.AggregateCodec?.ContainsSerializedReferences == true;
            GenericInstanceType viewType = MakeClosedType(
                module, api.AcaciaScriptHashSetDef, woven.ElementType);
            var cache = new FieldDefinition(
                $"<{memberName}>k__ReferenceHashSetViewCache",
                FieldAttributes.Family | FieldAttributes.NotSerialized,
                viewType);
            physicalOwner.Fields.Add(cache);
            woven.ShimCache = cache;

            var getter = new MethodDefinition(
                $"<{memberName}>k__ReferenceHashSetView",
                visibility | MethodAttributes.HideBySig,
                viewType);
            ILProcessor getterIl = getter.Body.GetILProcessor();
            Instruction reload = getterIl.Create(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldfld, cache);
            getterIl.Emit(OpCodes.Brtrue, reload);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            getterIl.Emit(OpCodes.Ldstr, fieldPlan.Manifest.Name);
            if (referenceAggregate)
            {
                EmitReferenceAggregateCodecDelegates(
                    module,
                    getterIl,
                    woven.AggregateCodec!,
                    woven.ElementType);
            }
            else
            {
                getterIl.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
                EmitOptionalAggregateCodecDelegates(
                    module, getterIl, woven.AggregateCodec, woven.ElementType);
            }
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldfld, woven.Field);
            getterIl.Emit(
                OpCodes.Call,
                GenericMethodOver(
                    referenceAggregate
                        ? createReferenceAggregateSetView
                        : createSetView,
                    woven.ElementType));
            getterIl.Emit(OpCodes.Stfld, cache);
            getterIl.Append(reload);
            getterIl.Emit(OpCodes.Ldfld, cache);
            getterIl.Emit(OpCodes.Ret);
            physicalOwner.Methods.Add(getter);
            woven.ShimGetter = getter;

            var setAll = new MethodDefinition(
                $"<{memberName}>k__ReferenceHashSetSetAll",
                visibility | MethodAttributes.HideBySig,
                module.TypeSystem.Void);
            setAll.Parameters.Add(new ParameterDefinition(
                "value", ParameterAttributes.None, woven.Field.FieldType));
            ILProcessor setAllIl = setAll.Body.GetILProcessor();
            setAllIl.Emit(OpCodes.Ldarg_0);
            setAllIl.Emit(OpCodes.Ldstr, fieldPlan.Manifest.Name);
            setAllIl.Emit(OpCodes.Ldarg_0);
            setAllIl.Emit(OpCodes.Call, getter);
            setAllIl.Emit(OpCodes.Ldarg_1);
            setAllIl.Emit(
                OpCodes.Call,
                GenericMethodOver(writeSetView, woven.ElementType));
            setAllIl.Emit(OpCodes.Ret);
            physicalOwner.Methods.Add(setAll);
            woven.SetAll = setAll;

            fieldPlan.ValueEncoder = CreateReferenceRoleValueEncoder(
                module,
                physicalOwner,
                memberName,
                woven.ElementType,
                woven.ElementTag,
                woven.AggregateCodec,
                isHashRole: true,
                valueWriterType,
                valueWriterWriteCollectionValue,
                valueWriterWriteReferenceAggregateCollectionValue);
        }
    }

    private static string PrepareReferenceCollectionScratch(FieldDefinition field)
    {
        string memberName = field.Name;
        field.Name = $"<{memberName}>k__AcaciaReferenceCollectionScratch";
        field.Attributes |= FieldAttributes.NotSerialized;
        return memberName;
    }

    private static MethodDefinition CreateReferenceRoleValueEncoder(
        ModuleDefinition module,
        TypeDefinition owner,
        string memberName,
        TypeReference valueType,
        byte tag,
        AggregateRoleCodec? aggregateCodec,
        bool isHashRole,
        TypeReference valueWriterType,
        MethodReference writeCollectionValue,
        MethodReference writeReferenceAggregateCollectionValue)
    {
        var method = new MethodDefinition(
            $"<{memberName}>k__ReferenceValueEncode",
            MethodAttributes.Family | MethodAttributes.Static | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        method.Parameters.Add(new ParameterDefinition(
            "writer", ParameterAttributes.None, valueWriterType));
        method.Parameters.Add(new ParameterDefinition(
            "value", ParameterAttributes.None, valueType));
        ILProcessor il = method.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldarg_1);
        if (aggregateCodec?.ContainsSerializedReferences == true)
        {
            EmitReferenceAggregateCodecDelegates(
                module,
                il,
                aggregateCodec,
                valueType);
        }
        else
        {
            il.Emit(OpCodes.Ldc_I4, (int)tag);
            EmitOptionalAggregateCodecDelegates(
                module, il, aggregateCodec, valueType);
        }
        il.Emit(OpCodes.Ldc_I4, isHashRole ? 1 : 0);
        il.Emit(
            OpCodes.Callvirt,
            GenericMethodOver(
                aggregateCodec?.ContainsSerializedReferences == true
                    ? writeReferenceAggregateCollectionValue
                    : writeCollectionValue,
                valueType));
        il.Emit(OpCodes.Ret);
        owner.Methods.Add(method);
        return method;
    }

    private static MethodDefinition CreateReferenceCaptureMethod(
        ModuleDefinition module,
        ReferenceObjectWeavePlan plan,
        string methodName,
        TypeReference writerType,
        MethodReference beginPayload,
        MethodReference writeFixedValue,
        MethodReference writeFixedValueBoxed,
        MethodReference writeFixedReference,
        MethodReference writeDynamicString,
        MethodReference writeDynamicArray,
        MethodReference getDetachedList,
        MethodReference getDetachedDictionary,
        MethodReference getDetachedSet,
        MethodReference writeDynamicList,
        MethodReference writeDynamicDictionary,
        MethodReference writeDynamicSet,
        MethodAttributes attributes)
    {
        var method = new MethodDefinition(
            methodName,
            attributes,
            module.TypeSystem.Void);
        method.Parameters.Add(new ParameterDefinition(
            "writer",
            ParameterAttributes.None,
            writerType));

        ManifestDynamicField[] dynamicFields = plan.Manifest.DynamicFields
            .OrderBy(field => field.Name, StringComparer.Ordinal)
            .ToArray();
        string[] dynamicNames = dynamicFields.Select(field => field.Name).ToArray();
        uint[] dynamicFieldIds = dynamicFields
            .Select(field => CanonicalFieldId(plan.Manifest, field.Name))
            .ToArray();
        ILProcessor il = method.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_1);
        il.Emit(OpCodes.Ldc_I8, unchecked((long)plan.Manifest.TypeId));
        il.Emit(OpCodes.Ldc_I4, ComputeBlobSize(plan.Manifest.FixedFields));
        il.Emit(OpCodes.Ldc_I4, dynamicFieldIds.Length);
        il.Emit(OpCodes.Newarr, module.TypeSystem.UInt32);
        for (int index = 0; index < dynamicFieldIds.Length; index++)
        {
            il.Emit(OpCodes.Dup);
            il.Emit(OpCodes.Ldc_I4, index);
            il.Emit(OpCodes.Ldc_I4, checked((int)dynamicFieldIds[index]));
            il.Emit(OpCodes.Stelem_I4);
        }
        il.Emit(OpCodes.Ldc_I4, dynamicNames.Length);
        il.Emit(OpCodes.Newarr, module.TypeSystem.String);
        for (int index = 0; index < dynamicNames.Length; index++)
        {
            il.Emit(OpCodes.Dup);
            il.Emit(OpCodes.Ldc_I4, index);
            il.Emit(OpCodes.Ldstr, dynamicNames[index]);
            il.Emit(OpCodes.Stelem_Ref);
        }
        il.Emit(OpCodes.Callvirt, beginPayload);
        foreach (ReferenceScratchFieldPlan field in plan.Fields)
        {
            WovenField woven = field.Woven;
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Ldc_I4, woven.Offset);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldfld, woven.Field);
            if (woven.Kind == FieldWeaveKind.SerializedReference)
            {
                if (ContainsOpenCecilType(woven.Field.FieldType))
                    il.Emit(OpCodes.Box, woven.Field.FieldType);
                il.Emit(OpCodes.Callvirt, writeFixedReference);
            }
            else if (ContainsOpenCecilType(woven.Field.FieldType))
            {
                il.Emit(OpCodes.Box, woven.Field.FieldType);
                il.Emit(OpCodes.Ldc_I4, (int)woven.Tag);
                il.Emit(OpCodes.Ldtoken, field.EffectiveFieldType);
                il.Emit(OpCodes.Call, module.ImportReference(
                    typeof(Type).GetMethod(
                        nameof(Type.GetTypeFromHandle),
                        new[] { typeof(RuntimeTypeHandle) })!));
                il.Emit(OpCodes.Callvirt, writeFixedValueBoxed);
            }
            else
            {
                il.Emit(OpCodes.Ldc_I4, (int)woven.Tag);
                var genericWrite = new GenericInstanceMethod(writeFixedValue);
                genericWrite.GenericArguments.Add(module.ImportReference(woven.Field.FieldType));
                il.Emit(OpCodes.Callvirt, genericWrite);
            }
        }
        foreach (ReferenceDynamicStringFieldPlan field in plan.DynamicStrings)
        {
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Ldc_I4, checked((int)field.Woven.FieldId));
            il.Emit(OpCodes.Ldstr, field.Manifest.Name);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldfld, field.Woven.Field);
            il.Emit(OpCodes.Callvirt, writeDynamicString);
        }
        foreach (ReferenceArrayFieldPlan field in plan.Arrays)
        {
            WovenArrayField woven = field.Woven;
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldstr, field.Manifest.Name);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldfld, woven.Field);
            EmitReferenceValueEncoderDelegate(
                module, il, field.ValueEncoder, woven.ElementType);
            il.Emit(
                OpCodes.Callvirt,
                GenericMethodOver(writeDynamicArray, woven.ElementType));
        }
        foreach (ReferenceListFieldPlan field in plan.Lists)
        {
            WovenListField woven = field.Woven;
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldstr, field.Manifest.Name);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldstr, field.Manifest.Name);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Call, woven.ShimGetter);
            il.Emit(
                OpCodes.Call,
                GenericMethodOver(getDetachedList, woven.ElementType));
            EmitReferenceValueEncoderDelegate(
                module, il, field.ValueEncoder, woven.ElementType);
            il.Emit(
                OpCodes.Callvirt,
                GenericMethodOver(writeDynamicList, woven.ElementType));
        }
        foreach (ReferenceDictionaryFieldPlan field in plan.Dictionaries)
        {
            WovenDictionaryField woven = field.Woven;
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldstr, field.Manifest.Name);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldstr, field.Manifest.Name);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Call, woven.ShimGetter);
            il.Emit(
                OpCodes.Call,
                GenericMethodOver(
                    getDetachedDictionary, woven.KeyType, woven.ValueType));
            EmitReferenceValueEncoderDelegate(
                module, il, field.KeyValueEncoder, woven.KeyType);
            EmitReferenceValueEncoderDelegate(
                module, il, field.ValueEncoder, woven.ValueType);
            il.Emit(
                OpCodes.Callvirt,
                GenericMethodOver(
                    writeDynamicDictionary, woven.KeyType, woven.ValueType));
        }
        foreach (ReferenceSetFieldPlan field in plan.Sets)
        {
            WovenSetField woven = field.Woven;
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldstr, field.Manifest.Name);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldstr, field.Manifest.Name);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Call, woven.ShimGetter);
            il.Emit(
                OpCodes.Call,
                GenericMethodOver(getDetachedSet, woven.ElementType));
            EmitReferenceValueEncoderDelegate(
                module, il, field.ValueEncoder, woven.ElementType);
            il.Emit(
                OpCodes.Callvirt,
                GenericMethodOver(writeDynamicSet, woven.ElementType));
        }
        foreach (WovenAggregateField aggregate in plan.Aggregates)
        {
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Call, aggregate.ReferenceCaptureHelper);
        }
        il.Emit(OpCodes.Ret);
        plan.Type.Methods.Add(method);
        plan.CapturePayload = method;
        return method;
    }

    private static void EmitReferenceValueEncoderDelegate(
        ModuleDefinition module,
        ILProcessor il,
        MethodDefinition method,
        TypeReference valueType)
    {
        TypeDefinition delegateDefinition = WeaveApi.ResolveEngineType(
            module,
            "Acacia.Engine.AcaciaReferenceValueEncoder`1",
            out bool delegateLocal);
        TypeReference delegateOpen = delegateLocal
            ? delegateDefinition
            : module.ImportReference(delegateDefinition);
        var delegateType = new GenericInstanceType(delegateOpen);
        delegateType.GenericArguments.Add(valueType);
        var constructor = new MethodReference(
            ".ctor", module.TypeSystem.Void, delegateType)
        {
            HasThis = true,
        };
        constructor.Parameters.Add(new ParameterDefinition(module.TypeSystem.Object));
        constructor.Parameters.Add(new ParameterDefinition(module.TypeSystem.IntPtr));
        il.Emit(OpCodes.Ldnull);
        il.Emit(OpCodes.Ldftn, method);
        il.Emit(OpCodes.Newobj, constructor);
    }

    private static int ComputeBlobSize(IReadOnlyList<ManifestField> fields)
    {
        if (fields.Count == 0)
        {
            return 0;
        }
        int[] offsets = ComputeLayout(fields);
        int unalignedSize = checked(offsets[^1] + fields[^1].Size);
        int alignment = fields.Max(field => field.Align);
        return checked(unalignedSize + (alignment - unalignedSize % alignment) % alignment);
    }

    private static void CreateReferenceDynamicStringProperty(
        ModuleDefinition module,
        ReferenceObjectWeavePlan owner,
        ReferenceDynamicStringFieldPlan fieldPlan,
        MethodReference isDetached,
        MethodReference readDynamicString,
        MethodReference writeDynamicString)
    {
        WovenField woven = fieldPlan.Woven;
        FieldDefinition scratch = woven.Field;
        TypeDefinition physicalOwner = scratch.DeclaringType;
        string propertyName = scratch.Name;
        RenameReferenceScratchField(
            module,
            scratch,
            $"<{propertyName}>k__AcaciaReferenceScratch");
        scratch.Attributes |= FieldAttributes.NotSerialized;
        MethodAttributes visibility = AccessorVisibility(scratch);

        var getter = new MethodDefinition(
            "get_" + propertyName,
            visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
            scratch.FieldType);
        ILProcessor getterIl = getter.Body.GetILProcessor();
        Instruction attachedRead = getterIl.Create(OpCodes.Ldarg_0);
        getterIl.Emit(OpCodes.Ldarg_0);
        getterIl.Emit(OpCodes.Ldflda, owner.AttachmentField);
        getterIl.Emit(OpCodes.Call, isDetached);
        getterIl.Emit(OpCodes.Brfalse, attachedRead);
        getterIl.Emit(OpCodes.Ldarg_0);
        getterIl.Emit(OpCodes.Ldfld, scratch);
        getterIl.Emit(OpCodes.Ret);
        getterIl.Append(attachedRead);
        getterIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        getterIl.Emit(OpCodes.Ldstr, woven.StorageName);
        getterIl.Emit(OpCodes.Call, readDynamicString);
        getterIl.Emit(OpCodes.Ret);
        physicalOwner.Methods.Add(getter);

        var setter = new MethodDefinition(
            "set_" + propertyName,
            visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        setter.Parameters.Add(new ParameterDefinition(
            "value", ParameterAttributes.None, scratch.FieldType));
        ILProcessor setterIl = setter.Body.GetILProcessor();
        Instruction attachedWrite = setterIl.Create(OpCodes.Ldarg_0);
        setterIl.Emit(OpCodes.Ldarg_0);
        setterIl.Emit(OpCodes.Ldflda, owner.AttachmentField);
        setterIl.Emit(OpCodes.Call, isDetached);
        setterIl.Emit(OpCodes.Brfalse, attachedWrite);
        setterIl.Emit(OpCodes.Ldarg_0);
        setterIl.Emit(OpCodes.Ldarg_1);
        setterIl.Emit(OpCodes.Stfld, scratch);
        setterIl.Emit(OpCodes.Ret);
        setterIl.Append(attachedWrite);
        setterIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        setterIl.Emit(OpCodes.Ldstr, woven.StorageName);
        setterIl.Emit(OpCodes.Ldarg_1);
        setterIl.Emit(OpCodes.Call, writeDynamicString);
        setterIl.Emit(OpCodes.Ret);
        physicalOwner.Methods.Add(setter);

        var property = new PropertyDefinition(
            propertyName,
            PropertyAttributes.None,
            scratch.FieldType)
        {
            GetMethod = getter,
            SetMethod = setter,
        };
        foreach (CustomAttribute attribute in scratch.CustomAttributes)
            property.CustomAttributes.Add(attribute);
        scratch.CustomAttributes.Clear();
        physicalOwner.Properties.Add(property);
        woven.Getter = getter;
        woven.Setter = setter;
    }

    private static void CreateReferenceScratchProperty(
        ModuleDefinition module,
        ReferenceObjectWeavePlan owner,
        ReferenceScratchFieldPlan fieldPlan,
        MethodReference isDetached,
        MethodReference readFixedValue,
        MethodReference writeFixedValue,
        MethodReference readReference,
        MethodReference writeReference)
    {
        WovenField woven = fieldPlan.Woven;
        FieldDefinition scratch = woven.Field;
        string propertyName = scratch.Name;
        scratch.Name = $"<{propertyName}>k__AcaciaReferenceScratch";
        scratch.Attributes |= FieldAttributes.NotSerialized;

        MethodAttributes visibility = AccessorVisibility(scratch);
        var getter = new MethodDefinition(
            "get_" + propertyName,
            visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
            scratch.FieldType);
        ILProcessor getterIl = getter.Body.GetILProcessor();
        Instruction attachedRead = getterIl.Create(OpCodes.Nop);
        getterIl.Emit(OpCodes.Ldarg_0);
        getterIl.Emit(OpCodes.Ldflda, owner.AttachmentField);
        getterIl.Emit(OpCodes.Call, isDetached);
        getterIl.Emit(OpCodes.Brfalse, attachedRead);
        getterIl.Emit(OpCodes.Ldarg_0);
        getterIl.Emit(OpCodes.Ldfld, scratch);
        getterIl.Emit(OpCodes.Ret);
        getterIl.Append(attachedRead);
        getterIl.Emit(OpCodes.Ldarg_0);
        if (woven.Kind == FieldWeaveKind.SerializedReference)
        {
            getterIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            getterIl.Emit(OpCodes.Ldc_I4, woven.Offset);
            getterIl.Emit(OpCodes.Ldstr, woven.StorageName);
            var genericRead = new GenericInstanceMethod(readReference);
            genericRead.GenericArguments.Add(module.ImportReference(scratch.FieldType));
            getterIl.Emit(OpCodes.Call, genericRead);
        }
        else
        {
            getterIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            getterIl.Emit(OpCodes.Ldc_I4, woven.Offset);
            getterIl.Emit(OpCodes.Ldc_I4, (int)woven.Tag);
            var genericRead = new GenericInstanceMethod(readFixedValue);
            genericRead.GenericArguments.Add(module.ImportReference(scratch.FieldType));
            getterIl.Emit(OpCodes.Call, genericRead);
        }
        getterIl.Emit(OpCodes.Ret);
        owner.Type.Methods.Add(getter);

        var setter = new MethodDefinition(
            "set_" + propertyName,
            visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        setter.Parameters.Add(new ParameterDefinition(
            "value",
            ParameterAttributes.None,
            scratch.FieldType));
        ILProcessor setterIl = setter.Body.GetILProcessor();
        Instruction attachedWrite = setterIl.Create(OpCodes.Nop);
        setterIl.Emit(OpCodes.Ldarg_0);
        setterIl.Emit(OpCodes.Ldflda, owner.AttachmentField);
        setterIl.Emit(OpCodes.Call, isDetached);
        setterIl.Emit(OpCodes.Brfalse, attachedWrite);
        setterIl.Emit(OpCodes.Ldarg_0);
        setterIl.Emit(OpCodes.Ldarg_1);
        setterIl.Emit(OpCodes.Stfld, scratch);
        setterIl.Emit(OpCodes.Ret);
        setterIl.Append(attachedWrite);
        setterIl.Emit(OpCodes.Ldarg_0);
        if (woven.Kind == FieldWeaveKind.SerializedReference)
        {
            setterIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            setterIl.Emit(OpCodes.Ldc_I4, woven.Offset);
            setterIl.Emit(OpCodes.Ldstr, woven.StorageName);
            setterIl.Emit(OpCodes.Ldarg_1);
            var genericWrite = new GenericInstanceMethod(writeReference);
            genericWrite.GenericArguments.Add(module.ImportReference(scratch.FieldType));
            setterIl.Emit(OpCodes.Call, genericWrite);
        }
        else
        {
            setterIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            setterIl.Emit(OpCodes.Ldc_I4, woven.Offset);
            setterIl.Emit(OpCodes.Ldarg_1);
            setterIl.Emit(OpCodes.Ldc_I4, (int)woven.Tag);
            var genericWrite = new GenericInstanceMethod(writeFixedValue);
            genericWrite.GenericArguments.Add(module.ImportReference(scratch.FieldType));
            setterIl.Emit(OpCodes.Call, genericWrite);
        }
        setterIl.Emit(OpCodes.Ret);
        owner.Type.Methods.Add(setter);

        var property = new PropertyDefinition(
            propertyName,
            PropertyAttributes.None,
            scratch.FieldType)
        {
            GetMethod = getter,
            SetMethod = setter,
        };
        foreach (CustomAttribute attribute in scratch.CustomAttributes)
        {
            property.CustomAttributes.Add(attribute);
        }
        scratch.CustomAttributes.Clear();
        owner.Type.Properties.Add(property);
        woven.Getter = getter;
        woven.Setter = setter;
    }

    private static void CreateReferenceScratchPropertyVariants(
        ModuleDefinition module,
        IReadOnlyList<(ReferenceObjectWeavePlan Plan, ReferenceScratchFieldPlan Field)> variants,
        MethodReference isDetached,
        MethodReference readFixedValue,
        MethodReference writeFixedValue,
        MethodReference readFixedBoxed,
        MethodReference writeFixedBoxed,
        MethodReference readReference,
        MethodReference writeReference)
    {
        (ReferenceObjectWeavePlan Plan, ReferenceScratchFieldPlan Field) first = variants[0];
        FieldDefinition scratch = first.Field.Woven.Field;
        TypeDefinition physicalOwner = scratch.DeclaringType;
        string propertyName = scratch.Name;
        RenameReferenceScratchField(
            module,
            scratch,
            $"<{propertyName}>k__AcaciaReferenceScratch");
        scratch.Attributes |= FieldAttributes.NotSerialized;
        MethodAttributes visibility = AccessorVisibility(scratch);
        bool needsDispatch = variants.Skip(1).Any(variant =>
            !ReferenceScratchLayoutsEquivalent(first.Field, variant.Field));

        var getter = new MethodDefinition(
            "get_" + propertyName,
            visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
            scratch.FieldType);
        ILProcessor getterIl = getter.Body.GetILProcessor();
        Instruction attachedRead = getterIl.Create(OpCodes.Nop);
        getterIl.Emit(OpCodes.Ldarg_0);
        getterIl.Emit(OpCodes.Ldflda, first.Plan.AttachmentField);
        getterIl.Emit(OpCodes.Call, isDetached);
        getterIl.Emit(OpCodes.Brfalse, attachedRead);
        getterIl.Emit(OpCodes.Ldarg_0);
        getterIl.Emit(OpCodes.Ldfld, scratch);
        getterIl.Emit(OpCodes.Ret);
        getterIl.Append(attachedRead);
        if (needsDispatch)
        {
            foreach ((ReferenceObjectWeavePlan plan, ReferenceScratchFieldPlan field) in variants)
            {
                Instruction next = getterIl.Create(OpCodes.Nop);
                EmitExactRuntimeTypeTest(module, getterIl, plan.ClosedType, next);
                EmitReferenceScratchRead(
                    module,
                    getterIl,
                    field,
                    readFixedValue,
                    readFixedBoxed,
                    readReference);
                getterIl.Emit(OpCodes.Ret);
                getterIl.Append(next);
            }
            EmitUnsupportedWovenLayout(module, getterIl, physicalOwner, "reference");
        }
        else
        {
            EmitReferenceScratchRead(
                module,
                getterIl,
                first.Field,
                readFixedValue,
                readFixedBoxed,
                readReference);
            getterIl.Emit(OpCodes.Ret);
        }
        physicalOwner.Methods.Add(getter);

        var setter = new MethodDefinition(
            "set_" + propertyName,
            visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        setter.Parameters.Add(new ParameterDefinition(
            "value",
            ParameterAttributes.None,
            scratch.FieldType));
        ILProcessor setterIl = setter.Body.GetILProcessor();
        Instruction attachedWrite = setterIl.Create(OpCodes.Nop);
        setterIl.Emit(OpCodes.Ldarg_0);
        setterIl.Emit(OpCodes.Ldflda, first.Plan.AttachmentField);
        setterIl.Emit(OpCodes.Call, isDetached);
        setterIl.Emit(OpCodes.Brfalse, attachedWrite);
        setterIl.Emit(OpCodes.Ldarg_0);
        setterIl.Emit(OpCodes.Ldarg_1);
        setterIl.Emit(OpCodes.Stfld, scratch);
        setterIl.Emit(OpCodes.Ret);
        setterIl.Append(attachedWrite);
        if (needsDispatch)
        {
            foreach ((ReferenceObjectWeavePlan plan, ReferenceScratchFieldPlan field) in variants)
            {
                Instruction next = setterIl.Create(OpCodes.Nop);
                EmitExactRuntimeTypeTest(module, setterIl, plan.ClosedType, next);
                EmitReferenceScratchWrite(
                    module,
                    setterIl,
                    field,
                    writeFixedValue,
                    writeFixedBoxed,
                    writeReference);
                setterIl.Emit(OpCodes.Ret);
                setterIl.Append(next);
            }
            EmitUnsupportedWovenLayout(module, setterIl, physicalOwner, "reference");
        }
        else
        {
            EmitReferenceScratchWrite(
                module,
                setterIl,
                first.Field,
                writeFixedValue,
                writeFixedBoxed,
                writeReference);
            setterIl.Emit(OpCodes.Ret);
        }
        physicalOwner.Methods.Add(setter);

        var property = new PropertyDefinition(
            propertyName,
            PropertyAttributes.None,
            scratch.FieldType)
        {
            GetMethod = getter,
            SetMethod = setter,
        };
        foreach (CustomAttribute attribute in scratch.CustomAttributes)
            property.CustomAttributes.Add(attribute);
        scratch.CustomAttributes.Clear();
        physicalOwner.Properties.Add(property);
        foreach ((ReferenceObjectWeavePlan _, ReferenceScratchFieldPlan field) in variants)
        {
            field.Woven.Getter = getter;
            field.Woven.Setter = setter;
        }
    }

    private static bool ReferenceScratchLayoutsEquivalent(
        ReferenceScratchFieldPlan left,
        ReferenceScratchFieldPlan right) =>
        left.Woven.Offset == right.Woven.Offset &&
        left.Woven.Size == right.Woven.Size &&
        left.Woven.Tag == right.Woven.Tag &&
        left.Woven.Kind == right.Woven.Kind &&
        string.Equals(left.Woven.StorageName, right.Woven.StorageName, StringComparison.Ordinal) &&
        string.Equals(
            CanonicalClosedCecilTypeName(left.EffectiveFieldType),
            CanonicalClosedCecilTypeName(right.EffectiveFieldType),
            StringComparison.Ordinal);

    private static void RenameReferenceScratchField(
        ModuleDefinition module,
        FieldDefinition field,
        string name)
    {
        List<FieldReference> references = module.GetTypes()
            .SelectMany(type => type.Methods)
            .Where(method => method.HasBody)
            .SelectMany(method => method.Body.Instructions)
            .Select(instruction => instruction.Operand)
            .OfType<FieldReference>()
            .Where(reference => ReferenceEquals(reference.Resolve(), field))
            .ToList();
        field.Name = name;
        foreach (FieldReference reference in references)
            reference.Name = name;
    }

    private static void EmitReferenceScratchRead(
        ModuleDefinition module,
        ILProcessor il,
        ReferenceScratchFieldPlan field,
        MethodReference readFixedValue,
        MethodReference readFixedBoxed,
        MethodReference readReference)
    {
        WovenField woven = field.Woven;
        TypeReference physicalType = woven.Field.FieldType;
        il.Emit(OpCodes.Ldarg_0);
        if (woven.Kind == FieldWeaveKind.SerializedReference)
        {
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldc_I4, woven.Offset);
            il.Emit(OpCodes.Ldstr, woven.StorageName);
            var genericRead = new GenericInstanceMethod(readReference);
            genericRead.GenericArguments.Add(
                ContainsOpenCecilType(physicalType)
                    ? module.TypeSystem.Object
                    : module.ImportReference(physicalType));
            il.Emit(OpCodes.Call, genericRead);
            if (ContainsOpenCecilType(physicalType))
                il.Emit(OpCodes.Unbox_Any, physicalType);
            return;
        }
        if (ContainsOpenCecilType(physicalType))
        {
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldc_I4, woven.Offset);
            il.Emit(OpCodes.Ldc_I4, (int)woven.Tag);
            il.Emit(OpCodes.Ldtoken, field.EffectiveFieldType);
            il.Emit(OpCodes.Call, module.ImportReference(
                typeof(Type).GetMethod(
                    nameof(Type.GetTypeFromHandle),
                    new[] { typeof(RuntimeTypeHandle) })!));
            il.Emit(OpCodes.Call, readFixedBoxed);
            il.Emit(OpCodes.Unbox_Any, physicalType);
            return;
        }
        il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        il.Emit(OpCodes.Ldc_I4, woven.Offset);
        il.Emit(OpCodes.Ldc_I4, (int)woven.Tag);
        il.Emit(
            OpCodes.Call,
            GenericMethodOver(readFixedValue, module.ImportReference(physicalType)));
    }

    private static void EmitReferenceScratchWrite(
        ModuleDefinition module,
        ILProcessor il,
        ReferenceScratchFieldPlan field,
        MethodReference writeFixedValue,
        MethodReference writeFixedBoxed,
        MethodReference writeReference)
    {
        WovenField woven = field.Woven;
        TypeReference physicalType = woven.Field.FieldType;
        il.Emit(OpCodes.Ldarg_0);
        if (woven.Kind == FieldWeaveKind.SerializedReference)
        {
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldc_I4, woven.Offset);
            il.Emit(OpCodes.Ldstr, woven.StorageName);
            il.Emit(OpCodes.Ldarg_1);
            if (ContainsOpenCecilType(physicalType))
                il.Emit(OpCodes.Box, physicalType);
            var genericWrite = new GenericInstanceMethod(writeReference);
            genericWrite.GenericArguments.Add(
                ContainsOpenCecilType(physicalType)
                    ? module.TypeSystem.Object
                    : module.ImportReference(physicalType));
            il.Emit(OpCodes.Call, genericWrite);
            return;
        }
        il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        il.Emit(OpCodes.Ldc_I4, woven.Offset);
        il.Emit(OpCodes.Ldarg_1);
        if (ContainsOpenCecilType(physicalType))
        {
            il.Emit(OpCodes.Box, physicalType);
            il.Emit(OpCodes.Ldc_I4, (int)woven.Tag);
            il.Emit(OpCodes.Ldtoken, field.EffectiveFieldType);
            il.Emit(OpCodes.Call, module.ImportReference(
                typeof(Type).GetMethod(
                    nameof(Type.GetTypeFromHandle),
                    new[] { typeof(RuntimeTypeHandle) })!));
            il.Emit(OpCodes.Call, writeFixedBoxed);
            return;
        }
        il.Emit(OpCodes.Ldc_I4, (int)woven.Tag);
        il.Emit(
            OpCodes.Call,
            GenericMethodOver(writeFixedValue, module.ImportReference(physicalType)));
    }

    private static void EmitExactRuntimeTypeTest(
        ModuleDefinition module,
        ILProcessor il,
        TypeReference closedType,
        Instruction mismatch)
    {
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Callvirt, module.ImportReference(
            typeof(object).GetMethod(nameof(object.GetType), Type.EmptyTypes)!));
        il.Emit(OpCodes.Ldtoken, closedType);
        il.Emit(OpCodes.Call, module.ImportReference(
            typeof(Type).GetMethod(
                nameof(Type.GetTypeFromHandle),
                new[] { typeof(RuntimeTypeHandle) })!));
        il.Emit(OpCodes.Ceq);
        il.Emit(OpCodes.Brfalse, mismatch);
    }

    private static void EmitUnsupportedWovenLayout(
        ModuleDefinition module,
        ILProcessor il,
        TypeDefinition owner,
        string layoutKind)
    {
        il.Emit(OpCodes.Ldstr,
            $"runtime type has no woven closed {layoutKind} layout for '{owner.FullName}'.");
        il.Emit(OpCodes.Newobj, module.ImportReference(
            typeof(InvalidOperationException).GetConstructor(new[] { typeof(string) })!));
        il.Emit(OpCodes.Throw);
    }

    private static void RewriteReferenceScratchFieldAccess(
        IReadOnlyList<MethodDefinition> methods,
        IReadOnlyDictionary<FieldDefinition, WovenField> plan,
        IReadOnlyList<ScalarAddressRewrite> addressRewrites)
    {
        var rewritesByMethod = addressRewrites
            .GroupBy(rewrite => rewrite.Method)
            .ToDictionary(group => group.Key, group => group.ToList());
        foreach (MethodDefinition method in methods)
        {
            if (rewritesByMethod.TryGetValue(method, out List<ScalarAddressRewrite>? rewrites))
            {
                foreach (ScalarAddressRewrite rewrite in rewrites)
                {
                    ApplyScalarAddressRewrite(rewrite);
                }
            }

            if (method.IsConstructor && !method.IsStatic)
            {
                continue;
            }
            foreach (Instruction instruction in method.Body.Instructions)
            {
                if (instruction.Operand is not FieldReference reference)
                {
                    continue;
                }
                FieldDefinition? definition = reference.Resolve();
                if (definition is null || !plan.TryGetValue(definition, out WovenField? woven))
                {
                    continue;
                }
                if (instruction.OpCode == OpCodes.Ldfld)
                {
                    instruction.OpCode = OpCodes.Call;
                    instruction.Operand = CloseReferenceAccessorForField(
                        method.Module,
                        woven.Getter,
                        reference);
                }
                else if (instruction.OpCode == OpCodes.Stfld)
                {
                    instruction.OpCode = OpCodes.Call;
                    instruction.Operand = CloseReferenceAccessorForField(
                        method.Module,
                        woven.Setter,
                        reference);
                }
            }
        }
    }

    private static MethodReference CloseReferenceAccessorForField(
        ModuleDefinition module,
        MethodDefinition accessor,
        FieldReference fieldReference)
    {
        if (!accessor.DeclaringType.HasGenericParameters ||
            fieldReference.DeclaringType is not GenericInstanceType context)
        {
            return accessor;
        }
        var closed = new MethodReference(
            accessor.Name,
            module.ImportReference(InflateTypeReference(accessor.ReturnType, context)),
            module.ImportReference(fieldReference.DeclaringType))
        {
            HasThis = accessor.HasThis,
            ExplicitThis = accessor.ExplicitThis,
            CallingConvention = accessor.CallingConvention,
        };
        foreach (ParameterDefinition parameter in accessor.Parameters)
        {
            closed.Parameters.Add(new ParameterDefinition(
                parameter.Name,
                parameter.Attributes,
                module.ImportReference(InflateTypeReference(parameter.ParameterType, context))));
        }
        return closed;
    }

    private static MethodDefinition CreateAttachmentMutationMethod(
        ModuleDefinition module,
        TypeDefinition type,
        FieldDefinition attachmentField,
        string name,
        MethodReference mutation,
        MethodAttributes attributes)
    {
        var method = new MethodDefinition(name, attributes, module.TypeSystem.Void);
        foreach (string parameterName in new[]
                 {
                     "entityBits",
                     "tableOwnerId",
                     "referenceId",
                     "typeId",
                     "layoutId",
                 })
        {
            method.Parameters.Add(new ParameterDefinition(
                parameterName,
                ParameterAttributes.None,
                module.TypeSystem.UInt64));
        }

        ILProcessor il = method.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldflda, attachmentField);
        il.Emit(OpCodes.Ldarg_1);
        il.Emit(OpCodes.Ldarg_2);
        il.Emit(OpCodes.Ldarg_3);
        il.Emit(OpCodes.Ldarg, method.Parameters[3]);
        il.Emit(OpCodes.Ldarg, method.Parameters[4]);
        il.Emit(OpCodes.Call, mutation);
        il.Emit(OpCodes.Stfld, attachmentField);
        il.Emit(OpCodes.Ret);
        type.Methods.Add(method);
        return method;
    }

    private sealed class ReferenceObjectWeavePlan
    {
        internal ReferenceObjectWeavePlan(
            TypeDefinition type,
            TypeReference closedType,
            ManifestType manifest,
            IReadOnlyList<ReferenceScratchFieldPlan> fields,
            IReadOnlyList<ReferenceDynamicStringFieldPlan> dynamicStrings,
            IReadOnlyList<ReferenceArrayFieldPlan> arrays,
            IReadOnlyList<ReferenceListFieldPlan> lists,
            IReadOnlyList<ReferenceDictionaryFieldPlan> dictionaries,
            IReadOnlyList<ReferenceSetFieldPlan> sets,
            IReadOnlyList<WovenAggregateField> aggregates)
        {
            Type = type;
            ClosedType = closedType;
            Manifest = manifest;
            Fields = fields;
            DynamicStrings = dynamicStrings;
            Arrays = arrays;
            Lists = lists;
            Dictionaries = dictionaries;
            Sets = sets;
            Aggregates = aggregates;
        }

        internal TypeDefinition Type { get; }
        internal TypeReference ClosedType { get; }
        internal ManifestType Manifest { get; }
        internal IReadOnlyList<ReferenceScratchFieldPlan> Fields { get; }
        internal IReadOnlyList<ReferenceDynamicStringFieldPlan> DynamicStrings { get; }
        internal IReadOnlyList<ReferenceArrayFieldPlan> Arrays { get; }
        internal IReadOnlyList<ReferenceListFieldPlan> Lists { get; }
        internal IReadOnlyList<ReferenceDictionaryFieldPlan> Dictionaries { get; }
        internal IReadOnlyList<ReferenceSetFieldPlan> Sets { get; }
        internal IReadOnlyList<WovenAggregateField> Aggregates { get; }
        internal FieldDefinition AttachmentField { get; set; } = null!;
        internal MethodDefinition CapturePayload { get; set; } = null!;
        internal MethodDefinition ClearScratch { get; set; } = null!;

        internal IEnumerable<FieldDefinition> CollectionScratchFields()
        {
            foreach (ReferenceDynamicStringFieldPlan field in DynamicStrings)
            {
                yield return field.Woven.Field;
            }
            foreach (ReferenceArrayFieldPlan field in Arrays)
            {
                yield return field.Woven.Field;
            }
            foreach (ReferenceListFieldPlan field in Lists)
            {
                yield return field.Woven.Field;
            }
            foreach (ReferenceDictionaryFieldPlan field in Dictionaries)
            {
                yield return field.Woven.Field;
            }
            foreach (ReferenceSetFieldPlan field in Sets)
            {
                yield return field.Woven.Field;
            }
            foreach (WovenAggregateField aggregate in Aggregates)
            {
                yield return aggregate.Field;
            }
        }

        internal IEnumerable<FieldDefinition> CollectionCacheFields()
        {
            foreach (ReferenceListFieldPlan field in Lists)
            {
                yield return field.Woven.ShimCache;
            }
            foreach (ReferenceDictionaryFieldPlan field in Dictionaries)
            {
                yield return field.Woven.ShimCache;
            }
            foreach (ReferenceSetFieldPlan field in Sets)
            {
                yield return field.Woven.ShimCache;
            }
        }
    }

    private sealed class ReferenceScratchFieldPlan
    {
        internal ReferenceScratchFieldPlan(
            WovenField woven,
            TypeReference effectiveFieldType)
        {
            Woven = woven;
            EffectiveFieldType = effectiveFieldType;
        }

        internal WovenField Woven { get; }
        internal TypeReference EffectiveFieldType { get; }
    }

    private sealed class ReferenceArrayFieldPlan
    {
        internal ReferenceArrayFieldPlan(ManifestDynamicField manifest, WovenArrayField woven)
        {
            Manifest = manifest;
            Woven = woven;
        }

        internal ManifestDynamicField Manifest { get; }
        internal WovenArrayField Woven { get; }
        internal MethodDefinition ValueEncoder { get; set; } = null!;
    }

    private sealed class ReferenceDynamicStringFieldPlan
    {
        internal ReferenceDynamicStringFieldPlan(
            ManifestDynamicField manifest,
            WovenField woven)
        {
            Manifest = manifest;
            Woven = woven;
        }

        internal ManifestDynamicField Manifest { get; }
        internal WovenField Woven { get; }
    }

    private sealed class ReferenceListFieldPlan
    {
        internal ReferenceListFieldPlan(ManifestDynamicField manifest, WovenListField woven)
        {
            Manifest = manifest;
            Woven = woven;
        }

        internal ManifestDynamicField Manifest { get; }
        internal WovenListField Woven { get; }
        internal MethodDefinition ValueEncoder { get; set; } = null!;
    }

    private sealed class ReferenceDictionaryFieldPlan
    {
        internal ReferenceDictionaryFieldPlan(
            ManifestDynamicField manifest,
            WovenDictionaryField woven)
        {
            Manifest = manifest;
            Woven = woven;
        }

        internal ManifestDynamicField Manifest { get; }
        internal WovenDictionaryField Woven { get; }
        internal MethodDefinition KeyValueEncoder { get; set; } = null!;
        internal MethodDefinition ValueEncoder { get; set; } = null!;
    }

    private sealed class ReferenceSetFieldPlan
    {
        internal ReferenceSetFieldPlan(ManifestDynamicField manifest, WovenSetField woven)
        {
            Manifest = manifest;
            Woven = woven;
        }

        internal ManifestDynamicField Manifest { get; }
        internal WovenSetField Woven { get; }
        internal MethodDefinition ValueEncoder { get; set; } = null!;
    }
}
