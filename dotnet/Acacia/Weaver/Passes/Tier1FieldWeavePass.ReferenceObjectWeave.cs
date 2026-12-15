using Acacia.Shared;
using Acacia.Weaver.ShippedMetadata;
using Mono.Cecil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private const string ReferenceAttachmentFullName = ManagedTypeNames.ReferenceAttachment;
    private const string ReferenceAttachmentFieldName = "<AcaciaReferenceAttachment>k__AcaciaWeaver";
    private const string ReferencePayloadWriterFullName = ManagedTypeNames.AcaciaReferencePayloadWriter;
    private const string ReferenceRuntimeFullName = ManagedTypeNames.ScriptReferenceRuntime;

    private static List<ReferenceObjectWeavePlan> BuildReferenceObjectPlans(
        ModuleDefinition module,
        IReadOnlyList<CanonicalTypeMetadata> referenceTypes
    )
    {
        Dictionary<FieldDefinition, WovenAggregateField> aggregatePlan = BuildAggregatePlan(module, referenceTypes);
        var plans = new List<ReferenceObjectWeavePlan>(referenceTypes.Count);
        foreach (CanonicalTypeMetadata manifestType in referenceTypes)
        {
            ResolvedManifestType resolvedType = ResolveWovenManifestType(module, manifestType);
            TypeDefinition type = resolvedType.Definition;
            if (
                type.Fields.Any(field => field.Name == ReferenceAttachmentFieldName)
                || type.Properties.Any(property => property.Name == "AcaciaReferenceAttachment")
                || type.Methods.Any(method =>
                    method.Name
                        is "BindAcaciaReference"
                            or "InvalidateAcaciaReference"
                            or "CaptureAcaciaReferencePayload"
                            or "ClearAcaciaReferenceScratch"
                )
            )
            {
                throw new WeaverException(
                    $"reference implementation '{manifestType.FullName}' collides with Weaver-owned "
                        + "attachment or payload-capture members."
                );
            }
            var fields = new List<ReferenceScratchFieldPlan>(manifestType.Layout.Fields.Count);
            for (int index = 0; index < manifestType.Layout.Fields.Count; index++)
            {
                CanonicalFieldLayout entry = manifestType.Layout.Fields[index];
                CanonicalFixedField manifestField = entry.Field;
                if (manifestField.MemberPath.Count != 1)
                    continue;
                (TypeDefinition Declaring, FieldDefinition Field)? located = LocateField(
                    type,
                    manifestField.MemberPath[0]
                );
                if (located is null)
                {
                    throw new WeaverException(
                        $"reference implementation '{manifestType.FullName}' has no instance field "
                            + $"'{manifestField.MemberPath[0]}' named by its mini-layout."
                    );
                }
                TypeReference effectiveFieldType = ResolveClosedFieldType(
                    module,
                    resolvedType.ClosedType,
                    located.Value.Declaring,
                    located.Value.Field.FieldType
                );
                (FieldWeaveKind kind, TypeReference? referenceElement) = ClassifyField(
                    manifestField,
                    located.Value.Field,
                    effectiveFieldType
                );
                if (kind is not FieldWeaveKind.Value and not FieldWeaveKind.SerializedReference)
                {
                    throw new WeaverException(
                        $"reference implementation field '{located.Value.Field.FullName}' uses fixed "
                            + $"storage kind {kind}, which the reference payload writer cannot capture exactly."
                    );
                }
                var woven = new WovenField(
                    located.Value.Declaring,
                    located.Value.Field,
                    entry.Offset,
                    manifestField.Size,
                    manifestField.TypeTag,
                    kind,
                    referenceElement,
                    manifestField.HasInitializer
                )
                {
                    StorageName = manifestField.Name,
                    FieldId = manifestType.FieldIds[manifestField.Name],
                };
                fields.Add(new ReferenceScratchFieldPlan(woven, effectiveFieldType));
            }

            var dynamicStrings = new List<ReferenceDynamicStringFieldPlan>();
            var arrays = new List<ReferenceArrayFieldPlan>();
            var lists = new List<ReferenceListFieldPlan>();
            var dictionaries = new List<ReferenceDictionaryFieldPlan>();
            var sets = new List<ReferenceSetFieldPlan>();
            var dynamicFields = new HashSet<FieldDefinition>();
            foreach (
                CanonicalDynamicField dynamicField in manifestType.DynamicFields.Where(field =>
                    field.MemberPath.Count == 1
                )
            )
            {
                (TypeDefinition Declaring, FieldDefinition Field)? located = LocateField(
                    type,
                    dynamicField.MemberPath[0]
                );
                if (located is null)
                {
                    throw new WeaverException(
                        $"reference implementation '{manifestType.FullName}' has no instance field "
                            + $"'{dynamicField.MemberPath[0]}' named by dynamic mini-layout field "
                            + $"'{dynamicField.Name}'."
                    );
                }
                if (!dynamicFields.Add(located.Value.Field))
                {
                    throw new WeaverException(
                        $"reference implementation '{manifestType.FullName}' maps more than one dynamic "
                            + $"mini-layout field to '{located.Value.Field.FullName}'."
                    );
                }

                FieldDefinition definition = located.Value.Field;
                TypeReference effectiveFieldType = ResolveClosedFieldType(
                    module,
                    resolvedType.ClosedType,
                    located.Value.Declaring,
                    definition.FieldType
                );
                switch (dynamicField.Kind)
                {
                    case ScriptFieldTagContract.DynamicScalarKind:
                    {
                        if (
                            dynamicField.ValueTag != ScriptFieldTagContract.String
                            || effectiveFieldType.FullName != StringFullName
                        )
                        {
                            throw UnsupportedReferenceCollectionRole(
                                manifestType,
                                dynamicField,
                                "a top-level dynamic string scalar"
                            );
                        }
                        var woven = new WovenField(
                            located.Value.Declaring,
                            definition,
                            0,
                            0,
                            ScriptFieldTagContract.String,
                            FieldWeaveKind.StringDynamic,
                            null,
                            dynamicField.HasInitializer
                        )
                        {
                            StorageName = dynamicField.Name,
                            FieldId = manifestType.FieldIds[dynamicField.Name],
                        };
                        dynamicStrings.Add(new ReferenceDynamicStringFieldPlan(dynamicField, woven));
                        break;
                    }

                    case ScriptFieldTagContract.DynamicArrayKind:
                    {
                        if (!IsDefinedCollectionElementTag(dynamicField.ElementTag))
                        {
                            throw UnsupportedReferenceCollectionRole(
                                manifestType,
                                dynamicField,
                                "a top-level array with a supported role"
                            );
                        }
                        if (effectiveFieldType is not ArrayType arrayType || arrayType.Rank != 1)
                        {
                            throw new WeaverException(
                                $"reference implementation field '{definition.FullName}' is tagged as "
                                    + "a dynamic array, but its compiled type is not a single-dimension T[]."
                            );
                        }
                        TypeReference elementType = module.ImportReference(arrayType.ElementType);
                        AggregateRoleCodec? aggregateCodec = ValidateAggregateRole(
                            module,
                            definition,
                            "element",
                            dynamicField.ElementTag,
                            elementType,
                            dynamicField.ElementLayout
                        );
                        ValidateScalarCollectionType(
                            definition,
                            "array",
                            "element",
                            dynamicField.ElementTag,
                            elementType
                        );
                        (ElementMarshalKind elementKind, TypeReference referenceType) = ClassifyElement(
                            dynamicField.ElementTag,
                            elementType,
                            definition,
                            dynamicField.ReferenceContract
                        );
                        var woven = new WovenArrayField(
                            located.Value.Declaring,
                            definition,
                            dynamicField.ElementTag,
                            elementType,
                            elementKind,
                            module.ImportReference(referenceType),
                            dynamicField.HasInitializer
                        )
                        {
                            AggregateCodec = aggregateCodec,
                            PreserveConstructorScratch = true,
                            FieldId = manifestType.FieldIds[dynamicField.Name],
                        };
                        arrays.Add(new ReferenceArrayFieldPlan(dynamicField, woven));
                        break;
                    }

                    case ScriptFieldTagContract.DynamicListKind:
                    {
                        if (!IsDefinedCollectionElementTag(dynamicField.ElementTag))
                        {
                            throw UnsupportedReferenceCollectionRole(
                                manifestType,
                                dynamicField,
                                "a top-level list with a supported role"
                            );
                        }
                        if (
                            effectiveFieldType is not GenericInstanceType listType
                            || listType.ElementType.FullName != ListOpenTypeFullName
                            || listType.GenericArguments.Count != 1
                        )
                        {
                            throw new WeaverException(
                                $"reference implementation field '{definition.FullName}' is tagged as "
                                    + "a dynamic list, but its compiled type is not List<T>."
                            );
                        }
                        TypeReference elementType = module.ImportReference(listType.GenericArguments[0]);
                        AggregateRoleCodec? aggregateCodec = ValidateAggregateRole(
                            module,
                            definition,
                            "element",
                            dynamicField.ElementTag,
                            elementType,
                            dynamicField.ElementLayout
                        );
                        ValidateScalarCollectionType(
                            definition,
                            "list",
                            "element",
                            dynamicField.ElementTag,
                            elementType
                        );
                        (ElementMarshalKind elementKind, TypeReference _) = ClassifyElement(
                            dynamicField.ElementTag,
                            elementType,
                            definition,
                            dynamicField.ReferenceContract
                        );
                        var woven = new WovenListField(
                            located.Value.Declaring,
                            definition,
                            dynamicField.ElementTag,
                            elementType,
                            elementKind,
                            dynamicField.HasInitializer
                        )
                        {
                            AggregateCodec = aggregateCodec,
                            PreserveConstructorScratch = true,
                            FieldId = manifestType.FieldIds[dynamicField.Name],
                        };
                        lists.Add(new ReferenceListFieldPlan(dynamicField, woven));
                        break;
                    }

                    case ScriptFieldTagContract.DynamicDictionaryKind:
                    {
                        if (
                            !IsSupportedDictionaryKeyTag(dynamicField.KeyTag)
                            || !IsDefinedCollectionElementTag(dynamicField.ValueTag)
                        )
                        {
                            throw UnsupportedReferenceCollectionRole(
                                manifestType,
                                dynamicField,
                                "a top-level dictionary with a supported scalar/string/aggregate "
                                    + "key and supported value role"
                            );
                        }
                        if (
                            effectiveFieldType is not GenericInstanceType dictionaryType
                            || dictionaryType.ElementType.FullName != DictionaryOpenTypeFullName
                            || dictionaryType.GenericArguments.Count != 2
                        )
                        {
                            throw new WeaverException(
                                $"reference implementation field '{definition.FullName}' is tagged as "
                                    + "a dynamic dictionary, but its compiled type is not "
                                    + "Dictionary<TKey,TValue>."
                            );
                        }
                        TypeReference keyType = module.ImportReference(dictionaryType.GenericArguments[0]);
                        TypeReference valueType = module.ImportReference(dictionaryType.GenericArguments[1]);
                        AggregateRoleCodec? keyCodec = ValidateAggregateRole(
                            module,
                            definition,
                            "key",
                            dynamicField.KeyTag,
                            keyType,
                            dynamicField.KeyLayout
                        );
                        AggregateRoleCodec? valueCodec = ValidateAggregateRole(
                            module,
                            definition,
                            "value",
                            dynamicField.ValueTag,
                            valueType,
                            dynamicField.ValueLayout
                        );
                        if (dynamicField.KeyTag != ScriptFieldTagContract.Aggregate)
                        {
                            byte? compiledKeyTag = ScalarTagForType(keyType);
                            if (compiledKeyTag != dynamicField.KeyTag)
                            {
                                string keyTagDetail = compiledKeyTag is null
                                    ? "no supported key tag"
                                    : $"tag {compiledKeyTag.Value}";
                                throw new WeaverException(
                                    $"reference implementation dictionary field "
                                        + $"'{definition.FullName}' carries key tag {dynamicField.KeyTag}, "
                                        + $"but compiled key type '{keyType.FullName}' maps to {keyTagDetail}."
                                );
                            }
                        }
                        ValidateScalarCollectionType(
                            definition,
                            "dictionary",
                            "value",
                            dynamicField.ValueTag,
                            valueType
                        );
                        (ElementMarshalKind keyKind, TypeReference _) = ClassifyElement(
                            dynamicField.KeyTag,
                            keyType,
                            definition
                        );
                        (ElementMarshalKind valueKind, TypeReference _) = ClassifyElement(
                            dynamicField.ValueTag,
                            valueType,
                            definition,
                            dynamicField.ReferenceContract
                        );
                        var woven = new WovenDictionaryField(
                            located.Value.Declaring,
                            definition,
                            dynamicField.KeyTag,
                            dynamicField.ValueTag,
                            keyType,
                            valueType,
                            keyKind,
                            valueKind,
                            dynamicField.HasInitializer
                        )
                        {
                            KeyAggregateCodec = keyCodec,
                            ValueAggregateCodec = valueCodec,
                            PreserveConstructorScratch = true,
                            FieldId = manifestType.FieldIds[dynamicField.Name],
                        };
                        dictionaries.Add(new ReferenceDictionaryFieldPlan(dynamicField, woven));
                        break;
                    }

                    case ScriptFieldTagContract.DynamicSetKind:
                    {
                        if (!IsDefinedCollectionElementTag(dynamicField.ElementTag))
                        {
                            throw UnsupportedReferenceCollectionRole(
                                manifestType,
                                dynamicField,
                                "a top-level hash set with a supported role"
                            );
                        }
                        if (
                            effectiveFieldType is not GenericInstanceType setType
                            || setType.ElementType.FullName != HashSetOpenTypeFullName
                            || setType.GenericArguments.Count != 1
                        )
                        {
                            throw new WeaverException(
                                $"reference implementation field '{definition.FullName}' is tagged as "
                                    + "a dynamic set, but its compiled type is not HashSet<T>."
                            );
                        }
                        TypeReference elementType = module.ImportReference(setType.GenericArguments[0]);
                        AggregateRoleCodec? aggregateCodec = ValidateAggregateRole(
                            module,
                            definition,
                            "element",
                            dynamicField.ElementTag,
                            elementType,
                            dynamicField.ElementLayout
                        );
                        ValidateScalarCollectionType(
                            definition,
                            "set",
                            "element",
                            dynamicField.ElementTag,
                            elementType
                        );
                        (ElementMarshalKind elementKind, TypeReference _) = ClassifyElement(
                            dynamicField.ElementTag,
                            elementType,
                            definition,
                            dynamicField.ReferenceContract
                        );
                        var woven = new WovenSetField(
                            located.Value.Declaring,
                            definition,
                            dynamicField.ElementTag,
                            elementType,
                            elementKind,
                            dynamicField.HasInitializer
                        )
                        {
                            AggregateCodec = aggregateCodec,
                            PreserveConstructorScratch = true,
                            FieldId = manifestType.FieldIds[dynamicField.Name],
                        };
                        sets.Add(new ReferenceSetFieldPlan(dynamicField, woven));
                        break;
                    }

                    default:
                        throw UnsupportedReferenceCollectionRole(
                            manifestType,
                            dynamicField,
                            "a top-level dynamic string, array, list, dictionary, or hash set with " + "supported roles"
                        );
                }
            }
            var aggregates = new List<WovenAggregateField>();
            foreach (
                CanonicalAggregateField aggregateManifest in manifestType.AggregateFields.Where(aggregate =>
                    aggregate.MemberPath.Count == 1
                )
            )
            {
                (TypeDefinition Declaring, FieldDefinition Field)? located = LocateField(
                    type,
                    aggregateManifest.MemberPath[0]
                );
                if (
                    located is null
                    || !aggregatePlan.TryGetValue(located.Value.Field, out WovenAggregateField? aggregate)
                )
                {
                    throw new WeaverException(
                        $"reference implementation '{manifestType.FullName}' aggregate root "
                            + $"'{aggregateManifest.Name}' has no compiled weave plan."
                    );
                }
                aggregates.Add(aggregate);
            }
            foreach (WovenAggregateField aggregate in aggregates)
            {
                aggregate.PreserveConstructorScratch = true;
            }

            plans.Add(
                new ReferenceObjectWeavePlan(
                    type,
                    resolvedType.ClosedType,
                    manifestType,
                    fields,
                    dynamicStrings,
                    arrays,
                    lists,
                    dictionaries,
                    sets,
                    aggregates
                )
            );
        }
        return plans;
    }
}
