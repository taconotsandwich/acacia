using Acacia.Shared;
using Acacia.Weaver.ShippedMetadata;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static TypeReference ResolveClosedFieldType(
        ModuleDefinition module,
        TypeReference closedOwner,
        TypeDefinition declaringType,
        TypeReference fieldType
    )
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
                return module.ImportReference(InflateTypeReference(fieldType, current as GenericInstanceType));
            }
            current = definition.BaseType is null
                ? null
                : InflateTypeReference(definition.BaseType, current as GenericInstanceType);
        }
        throw new WeaverException(
            $"cannot resolve closed declaring context for inherited field "
                + $"'{declaringType.FullName}::{fieldType.FullName}' from "
                + $"'{closedOwner.FullName}'."
        );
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
        MethodReference valueWriterWriteReferenceAggregateCollectionValue
    )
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
                    valueWriterWriteReferenceAggregateCollectionValue
                );
            }

            string safeName = SafeGeneratedIdentifier(propertyName);
            var attachedGetter = new MethodDefinition(
                $"<{safeName}>k__ReferenceAggregateAttachedGet",
                MethodAttributes.Private | MethodAttributes.HideBySig,
                module.ImportReference(aggregate.Field.FieldType)
            );
            EmitAggregateRootGetter(module, attachedGetter, aggregate);
            plan.Type.Methods.Add(attachedGetter);

            MethodAttributes visibility = AccessorVisibility(aggregate.Field);
            var getter = new MethodDefinition(
                "get_" + propertyName,
                visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
                module.ImportReference(aggregate.Field.FieldType)
            );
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
                module.TypeSystem.Void
            );
            setter.Parameters.Add(
                new ParameterDefinition(
                    "value",
                    ParameterAttributes.None,
                    module.ImportReference(aggregate.Field.FieldType)
                )
            );
            EmitReferenceAggregateRootSetter(
                module,
                api,
                setter,
                aggregate,
                plan.AttachmentField,
                isDetached,
                beginAggregateWrite,
                commitAggregateWrite
            );
            plan.Type.Methods.Add(setter);
            aggregate.Setter = setter;

            var property = new PropertyDefinition(
                propertyName,
                PropertyAttributes.None,
                module.ImportReference(aggregate.Field.FieldType)
            )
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
                writeDynamicSet
            );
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
        MethodReference valueWriterWriteReferenceAggregateCollectionValue
    )
    {
        var synthetic = new FieldDefinition(
            leaf.StorageName,
            FieldAttributes.Private,
            module.ImportReference(leaf.ValueType)
        );
        plan.Type.Fields.Add(synthetic);
        try
        {
            if (leaf.FixedField is not null)
            {
                CanonicalFixedField manifest = leaf.FixedField;
                (FieldWeaveKind kind, TypeReference? referenceType) = ClassifyAggregateFixedLeaf(
                    manifest,
                    leaf.ValueType,
                    synthetic
                );
                if (kind is not FieldWeaveKind.Value and not FieldWeaveKind.SerializedReference)
                {
                    throw new WeaverException(
                        $"reference aggregate fixed leaf '{leaf.StorageName}' uses unsupported "
                            + $"reference-object storage kind {kind}."
                    );
                }
                var scalar = new WovenField(
                    plan.Type,
                    synthetic,
                    leaf.FixedOffset,
                    manifest.Size,
                    manifest.TypeTag,
                    kind,
                    referenceType,
                    manifest.HasInitializer
                )
                {
                    StorageName = leaf.StorageName,
                    FieldId = leaf.FieldId,
                };
                leaf.Scalar = scalar;
                leaf.Getter = CreateReferenceAggregateFixedLeafGetter(module, plan.Type, leaf, scalar, runtime);
                return;
            }

            CanonicalDynamicField dynamic = leaf.DynamicField!;
            if (dynamic.Kind == ScriptFieldTagContract.DynamicScalarKind)
            {
                if (dynamic.ValueTag != ScriptFieldTagContract.String || leaf.ValueType.FullName != StringFullName)
                {
                    throw new WeaverException(
                        $"reference aggregate dynamic leaf '{leaf.StorageName}' is not a string scalar."
                    );
                }
                leaf.Scalar = new WovenField(
                    plan.Type,
                    synthetic,
                    0,
                    0,
                    ScriptFieldTagContract.String,
                    FieldWeaveKind.StringDynamic,
                    null,
                    dynamic.HasInitializer
                )
                {
                    StorageName = leaf.StorageName,
                    FieldId = leaf.FieldId,
                };
                leaf.Getter = CreateReferenceAggregateStringLeafGetter(
                    module,
                    plan.Type,
                    leaf,
                    runtime.ReadDynamicString
                );
                return;
            }

            switch (dynamic.Kind)
            {
                case ScriptFieldTagContract.DynamicArrayKind:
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
                        valueWriterWriteReferenceAggregateCollectionValue
                    );
                    break;
                case ScriptFieldTagContract.DynamicListKind:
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
                        valueWriterWriteReferenceAggregateCollectionValue
                    );
                    break;
                case ScriptFieldTagContract.DynamicDictionaryKind:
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
                        valueWriterWriteReferenceAggregateCollectionValue
                    );
                    break;
                case ScriptFieldTagContract.DynamicSetKind:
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
                        valueWriterWriteReferenceAggregateCollectionValue
                    );
                    break;
                default:
                    throw new WeaverException(
                        $"reference aggregate dynamic leaf '{leaf.StorageName}' uses unsupported kind "
                            + $"{dynamic.Kind}."
                    );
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
        ReferenceAggregateRuntimeApi runtime
    )
    {
        var getter = new MethodDefinition(
            $"<{SafeGeneratedIdentifier(leaf.StorageName)}>k__ReferenceAggregateLeafGet",
            MethodAttributes.Private | MethodAttributes.HideBySig,
            module.ImportReference(leaf.ValueType)
        );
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
        MethodReference readDynamicString
    )
    {
        var getter = new MethodDefinition(
            $"<{SafeGeneratedIdentifier(leaf.StorageName)}>k__ReferenceAggregateLeafGet",
            MethodAttributes.Private | MethodAttributes.HideBySig,
            module.TypeSystem.String
        );
        ILProcessor il = getter.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, checked((int)leaf.FieldId));
        il.Emit(OpCodes.Ldstr, leaf.StorageName);
        il.Emit(OpCodes.Call, readDynamicString);
        il.Emit(OpCodes.Ret);
        owner.Methods.Add(getter);
        return getter;
    }
}
