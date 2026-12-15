using Acacia.Shared;
using Acacia.Weaver.ShippedMetadata;
using Mono.Cecil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static bool IsNestedUnder(IReadOnlyList<string> path, string rootName) =>
        path.Count > 1 && path[0] == rootName;

    private static bool AggregatePlansEquivalent(WovenAggregateField left, WovenAggregateField right)
    {
        if (left.Leaves.Count != right.Leaves.Count || left.Nodes.Count != right.Nodes.Count)
        {
            return false;
        }
        AggregateRootLeaf[] leftLeaves = left.Leaves.OrderBy(leaf => leaf.StorageName).ToArray();
        AggregateRootLeaf[] rightLeaves = right.Leaves.OrderBy(leaf => leaf.StorageName).ToArray();
        for (int index = 0; index < leftLeaves.Length; index++)
        {
            AggregateRootLeaf first = leftLeaves[index];
            AggregateRootLeaf second = rightLeaves[index];
            if (
                first.StorageName != second.StorageName
                || first.FixedOffset != second.FixedOffset
                || first.ValueType.FullName != second.ValueType.FullName
                || !AggregateSegmentsEquivalent(first.Segments, second.Segments)
            )
            {
                return false;
            }
            if (
                first.FixedField is CanonicalFixedField firstFixed
                && second.FixedField is CanonicalFixedField secondFixed
            )
            {
                if (
                    firstFixed.Size != secondFixed.Size
                    || firstFixed.Align != secondFixed.Align
                    || firstFixed.TypeTag != secondFixed.TypeTag
                )
                {
                    return false;
                }
                continue;
            }
            if (
                first.DynamicField is not CanonicalDynamicField firstDynamic
                || second.DynamicField is not CanonicalDynamicField secondDynamic
                || firstDynamic.Kind != secondDynamic.Kind
                || firstDynamic.ValueTag != secondDynamic.ValueTag
                || firstDynamic.ElementTag != secondDynamic.ElementTag
                || firstDynamic.KeyTag != secondDynamic.KeyTag
                || !AggregateLayoutsEquivalent(firstDynamic.ElementLayout, secondDynamic.ElementLayout)
                || !AggregateLayoutsEquivalent(firstDynamic.KeyLayout, secondDynamic.KeyLayout)
                || !AggregateLayoutsEquivalent(firstDynamic.ValueLayout, secondDynamic.ValueLayout)
            )
            {
                return false;
            }
        }
        for (int index = 0; index < left.Nodes.Count; index++)
        {
            AggregateNode first = left.Nodes[index];
            AggregateNode second = right.Nodes[index];
            if (
                first.Key != second.Key
                || first.ParentKey != second.ParentKey
                || first.ValueType.FullName != second.ValueType.FullName
                || first.Segment.Field != second.Segment.Field
            )
            {
                return false;
            }
        }
        return true;
    }

    private static bool AggregateSegmentsEquivalent(
        IReadOnlyList<ResolvedAggregateSegment> left,
        IReadOnlyList<ResolvedAggregateSegment> right
    )
    {
        if (left.Count != right.Count)
        {
            return false;
        }
        for (int index = 0; index < left.Count; index++)
        {
            if (
                left[index].Field != right[index].Field
                || left[index].OwnerType.FullName != right[index].OwnerType.FullName
                || left[index].ValueType.FullName != right[index].ValueType.FullName
            )
            {
                return false;
            }
        }
        return true;
    }

    private static bool AggregateLayoutsEquivalent(
        IReadOnlyList<CanonicalAggregateLeaf> left,
        IReadOnlyList<CanonicalAggregateLeaf> right
    )
    {
        if (left.Count != right.Count)
        {
            return false;
        }
        for (int index = 0; index < left.Count; index++)
        {
            if (
                left[index].Tag != right[index].Tag
                || !string.Equals(left[index].Path, right[index].Path, StringComparison.Ordinal)
            )
            {
                return false;
            }
        }
        return true;
    }

    private static void ValidateAggregateNodeShape(
        TypeReference compiledType,
        CanonicalAggregateField manifest,
        string site
    )
    {
        bool compiledValueType = IsValueType(compiledType);
        if (compiledValueType != manifest.IsValueType)
        {
            throw new WeaverException(
                $"aggregate metadata skew at '{site}': manifest type '{manifest.TypeName}' says "
                    + $"isValueType={manifest.IsValueType}, but compiled type '{compiledType.FullName}' says "
                    + $"isValueType={compiledValueType}."
            );
        }
        TypeDefinition? definition = SafeResolve(compiledType);
        if (
            definition is null
            || definition.IsEnum
            || !definition.IsValueType && (definition.IsAbstract || definition.IsInterface)
        )
        {
            throw new WeaverException(
                $"aggregate metadata at '{site}' resolves to unsupported compiled type "
                    + $"'{compiledType.FullName}'. Aggregates must be concrete classes or non-enum structs."
            );
        }
        if (!definition.IsSerializable)
        {
            throw new WeaverException(
                $"aggregate metadata at '{site}' resolves to non-[Serializable] type " + $"'{compiledType.FullName}'."
            );
        }
    }

    private static IReadOnlyList<ResolvedAggregateSegment> ResolveAggregatePath(
        ModuleDefinition module,
        TypeReference rootType,
        IReadOnlyList<string> path,
        string site
    )
    {
        if (path.Count == 0)
        {
            throw new WeaverException($"{site} has an empty relative member path.");
        }
        TypeReference currentType = module.ImportReference(rootType);
        var segments = new List<ResolvedAggregateSegment>();
        foreach (string memberName in path)
        {
            (FieldDefinition Field, TypeReference OwnerType)? resolvedField = ResolveAggregateField(
                module,
                currentType,
                memberName
            );
            if (resolvedField is null)
            {
                throw new WeaverException(
                    $"{site} names missing instance field '{memberName}' on compiled type "
                        + $"'{currentType.FullName}' or its same-assembly serializable base chain."
                );
            }
            FieldDefinition field = resolvedField.Value.Field;
            TypeReference ownerType = resolvedField.Value.OwnerType;
            TypeDefinition definition = field.DeclaringType;
            if (field.IsInitOnly)
            {
                throw new WeaverException(
                    $"{site} reaches readonly field '{field.FullName}', which cannot be decomposed by value."
                );
            }
            if (field.DeclaringType.Module != module)
            {
                throw new WeaverException(
                    $"{site} reaches field '{field.FullName}' in another assembly; access helpers cannot "
                        + "be injected without widening that dependency's private fields."
                );
            }
            TypeReference valueType = CloseAggregateFieldType(module, field.FieldType, definition, ownerType);
            segments.Add(
                new ResolvedAggregateSegment(ownerType, field, valueType, EnsureAggregateAccessors(module, field))
            );
            currentType = valueType;
        }
        return segments;
    }

    private static void AddAggregateNodes(
        Dictionary<string, AggregateNode> nodes,
        IReadOnlyList<ResolvedAggregateSegment> segments
    )
    {
        for (int index = 0; index + 1 < segments.Count; index++)
        {
            string key = string.Join("\u001f", segments.Take(index + 1).Select(segment => segment.Field.Name));
            string parentKey =
                index == 0
                    ? string.Empty
                    : string.Join("\u001f", segments.Take(index).Select(segment => segment.Field.Name));
            ResolvedAggregateSegment segment = segments[index];
            nodes.TryAdd(key, new AggregateNode(key, parentKey, index + 1, segment.ValueType, segment));
        }
    }

    private static (FieldDefinition Field, TypeReference OwnerType)? ResolveAggregateField(
        ModuleDefinition module,
        TypeReference startType,
        string fieldName
    )
    {
        TypeReference currentType = module.ImportReference(startType);
        (FieldDefinition Field, TypeReference OwnerType)? found = null;
        while (true)
        {
            TypeDefinition? definition = SafeResolve(currentType);
            if (definition is null)
            {
                return null;
            }
            FieldDefinition? field = definition.Fields.FirstOrDefault(candidate =>
                candidate.Name == fieldName && IsSerializedAggregateField(candidate)
            );
            if (field is not null)
            {
                if (found is not null)
                {
                    throw new WeaverException(
                        $"aggregate member path segment '{fieldName}' is ambiguous: serialized "
                            + $"instance fields '{found.Value.Field.FullName}' and '{field.FullName}' hide "
                            + "one another across the same aggregate hierarchy."
                    );
                }
                found = (field, currentType);
            }
            if (definition.BaseType is null || definition.BaseType.FullName is "System.Object" or "System.ValueType")
            {
                return found;
            }
            TypeReference closedBase = CloseAggregateFieldType(module, definition.BaseType, definition, currentType);
            TypeDefinition? baseDefinition = SafeResolve(closedBase);
            if (baseDefinition is null || baseDefinition.Module != module)
            {
                throw new WeaverException(
                    $"aggregate type '{startType.FullName}' traverses base '{closedBase.FullName}' "
                        + "outside the assembly being woven; aggregate base fields require same-assembly "
                        + "access helpers."
                );
            }
            if (!baseDefinition.IsSerializable)
            {
                throw new WeaverException(
                    $"aggregate type '{startType.FullName}' traverses non-[Serializable] base "
                        + $"'{closedBase.FullName}'. Every aggregate base must be [Serializable]."
                );
            }
            currentType = closedBase;
        }
    }

    private static bool IsSerializedAggregateField(FieldDefinition field)
    {
        if (field.IsStatic || field.IsInitOnly || field.IsNotSerialized)
        {
            return false;
        }
        return field.IsPublic
            || field.CustomAttributes.Any(attribute =>
                IsExactEngineType(attribute.AttributeType, ManagedTypeNames.SerializeFieldAttribute)
            );
    }

    private static void ValidateAggregateDynamicReferenceLeafPlan(
        ModuleDefinition module,
        FieldDefinition site,
        CanonicalDynamicField manifest,
        TypeReference compiledType
    )
    {
        switch (manifest.Kind)
        {
            case ScriptFieldTagContract.DynamicArrayKind when compiledType is ArrayType { Rank: 1 } array:
                ValidateAggregateReferenceCollectionRole(
                    module,
                    site,
                    "element",
                    manifest.ElementTag,
                    array.ElementType,
                    manifest.ElementLayout,
                    manifest.ReferenceContract
                );
                return;
            case ScriptFieldTagContract.DynamicListKind
                when compiledType is GenericInstanceType list
                    && list.ElementType.FullName == ListOpenTypeFullName
                    && list.GenericArguments.Count == 1:
                ValidateAggregateReferenceCollectionRole(
                    module,
                    site,
                    "element",
                    manifest.ElementTag,
                    list.GenericArguments[0],
                    manifest.ElementLayout,
                    manifest.ReferenceContract
                );
                return;
            case ScriptFieldTagContract.DynamicSetKind
                when compiledType is GenericInstanceType set
                    && set.ElementType.FullName == HashSetOpenTypeFullName
                    && set.GenericArguments.Count == 1:
                ValidateAggregateReferenceCollectionRole(
                    module,
                    site,
                    "element",
                    manifest.ElementTag,
                    set.GenericArguments[0],
                    manifest.ElementLayout,
                    manifest.ReferenceContract
                );
                return;
            case ScriptFieldTagContract.DynamicDictionaryKind
                when compiledType is GenericInstanceType dictionary
                    && dictionary.ElementType.FullName == DictionaryOpenTypeFullName
                    && dictionary.GenericArguments.Count == 2:
                ValidateAggregateReferenceCollectionRole(
                    module,
                    site,
                    "key",
                    manifest.KeyTag,
                    dictionary.GenericArguments[0],
                    manifest.KeyLayout,
                    referenceContract: null
                );
                ValidateAggregateReferenceCollectionRole(
                    module,
                    site,
                    "value",
                    manifest.ValueTag,
                    dictionary.GenericArguments[1],
                    manifest.ValueLayout,
                    manifest.ReferenceContract
                );
                return;
            default:
                throw new WeaverException(
                    $"aggregate dynamic reference leaf '{manifest.Name}' has compiled type "
                        + $"'{compiledType.FullName}' incompatible with dynamic kind {manifest.Kind}."
                );
        }
    }

    private static void ValidateAggregateReferenceCollectionRole(
        ModuleDefinition module,
        FieldDefinition site,
        string role,
        byte tag,
        TypeReference compiledType,
        IReadOnlyList<CanonicalAggregateLeaf> layout,
        CanonicalReferenceContract? referenceContract
    )
    {
        _ = ValidateAggregateRole(module, site, role, tag, compiledType, layout);
        _ = ClassifyElement(tag, compiledType, site, referenceContract);
    }

    private static void CreateAggregateField(ModuleDefinition module, WeaveApi api, WovenAggregateField woven)
    {
        foreach (AggregateRootLeaf leaf in woven.Leaves)
        {
            CreateAggregateLeafForwarders(module, api, woven, leaf);
        }

        FieldDefinition field = woven.Field;
        MethodAttributes visibility = AccessorVisibility(field);
        var getter = new MethodDefinition(
            "get_" + field.Name,
            visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
            module.ImportReference(field.FieldType)
        );
        EmitAggregateRootGetter(module, getter, woven);
        woven.DeclaringType.Methods.Add(getter);
        woven.Getter = getter;

        var setter = new MethodDefinition(
            "set_" + field.Name,
            visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
            module.TypeSystem.Void
        );
        setter.Parameters.Add(
            new ParameterDefinition("value", ParameterAttributes.None, module.ImportReference(field.FieldType))
        );
        EmitAggregateRootSetter(module, api, setter, woven);
        woven.DeclaringType.Methods.Add(setter);
        woven.Setter = setter;

        var property = new PropertyDefinition(
            field.Name,
            PropertyAttributes.None,
            module.ImportReference(field.FieldType)
        )
        {
            GetMethod = getter,
            SetMethod = setter,
        };
        foreach (CustomAttribute attribute in field.CustomAttributes)
        {
            property.CustomAttributes.Add(attribute);
        }
        woven.DeclaringType.Properties.Add(property);
    }

    private static void CreateAggregateLeafForwarders(
        ModuleDefinition module,
        WeaveApi api,
        WovenAggregateField root,
        AggregateRootLeaf leaf
    )
    {
        var synthetic = new FieldDefinition(
            leaf.StorageName,
            FieldAttributes.Private,
            module.ImportReference(leaf.ValueType)
        );
        root.DeclaringType.Fields.Add(synthetic);
        try
        {
            if (leaf.FixedField is not null)
            {
                CreateAggregateFixedLeafForwarders(module, api, root.DeclaringType, synthetic, leaf);
                return;
            }

            CanonicalDynamicField dynamic = leaf.DynamicField!;
            switch (dynamic.Kind)
            {
                case ScriptFieldTagContract.DynamicScalarKind when dynamic.ValueTag == ScriptFieldTagContract.String:
                    CreateAggregateStringLeafForwarders(module, api, root.DeclaringType, synthetic, leaf);
                    break;
                case ScriptFieldTagContract.DynamicArrayKind:
                    CreateAggregateArrayLeafForwarders(module, api, root.DeclaringType, synthetic, leaf, dynamic);
                    break;
                case ScriptFieldTagContract.DynamicListKind:
                    CreateAggregateListLeafForwarders(module, api, root.DeclaringType, synthetic, leaf, dynamic);
                    break;
                case ScriptFieldTagContract.DynamicDictionaryKind:
                    CreateAggregateDictionaryLeafForwarders(module, api, root.DeclaringType, synthetic, leaf, dynamic);
                    break;
                case ScriptFieldTagContract.DynamicSetKind:
                    CreateAggregateSetLeafForwarders(module, api, root.DeclaringType, synthetic, leaf, dynamic);
                    break;
                default:
                    throw new WeaverException(
                        $"aggregate dynamic leaf '{leaf.StorageName}' uses unsupported kind/tag "
                            + $"{dynamic.Kind}/{dynamic.ValueTag}."
                    );
            }
        }
        finally
        {
            root.DeclaringType.Fields.Remove(synthetic);
        }
    }

    private static void CreateAggregateFixedLeafForwarders(
        ModuleDefinition module,
        WeaveApi api,
        TypeDefinition owner,
        FieldDefinition synthetic,
        AggregateRootLeaf leaf
    )
    {
        CanonicalFixedField manifest = leaf.FixedField!;
        (FieldWeaveKind kind, TypeReference? referenceType) = ClassifyAggregateFixedLeaf(
            manifest,
            leaf.ValueType,
            synthetic
        );
        var scalar = new WovenField(
            owner,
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
        CreateAggregateScalarLeafMethods(module, api, owner, scalar, leaf);
    }

    private static (FieldWeaveKind Kind, TypeReference? ReferenceType) ClassifyAggregateFixedLeaf(
        CanonicalFixedField manifest,
        TypeReference valueType,
        FieldDefinition site
    )
    {
        if (ScriptFieldTagContract.IsValueTag(manifest.TypeTag))
        {
            byte? compiledTag = ScalarTagForType(valueType);
            if (compiledTag != manifest.TypeTag)
            {
                throw new WeaverException(
                    $"aggregate fixed leaf '{manifest.Name}' carries tag {manifest.TypeTag}, but compiled "
                        + $"type '{valueType.FullName}' maps to "
                        + $"{(compiledTag is null ? "no scalar tag" : $"tag {compiledTag.Value}")}."
                );
            }
            ValidateFixedStorageShape(manifest, site.FullName);
            return (FieldWeaveKind.Value, null);
        }
        if (
            manifest.TypeTag == ScriptFieldTagContract.AssetRef
            && valueType is GenericInstanceType asset
            && IsExactEngineType(asset.ElementType, AssetRefOpenTypeName)
            && asset.GenericArguments.Count == 1
        )
        {
            ValidateFixedStorageShape(manifest, site.FullName);
            return (FieldWeaveKind.AssetRef, asset.GenericArguments[0]);
        }
        if (manifest.TypeTag == ScriptFieldTagContract.WorldRef && InheritsFrom(valueType, NodeFullName))
        {
            ValidateFixedStorageShape(manifest, site.FullName);
            return (FieldWeaveKind.NodeRef, valueType);
        }
        if (manifest.TypeTag == ScriptFieldTagContract.WorldRef && InheritsFrom(valueType, ComponentFullName))
        {
            ValidateFixedStorageShape(manifest, site.FullName);
            return (FieldWeaveKind.ComponentRef, valueType);
        }
        if (manifest.TypeTag == ScriptFieldTagContract.ReferenceRid)
        {
            ValidateCompiledReferenceContract(
                valueType,
                manifest.ReferenceContract,
                $"aggregate fixed leaf '{manifest.Name}'"
            );
            ValidateFixedStorageShape(manifest, site.FullName);
            return (FieldWeaveKind.SerializedReference, valueType);
        }
        throw new WeaverException(
            $"aggregate fixed leaf '{manifest.Name}' carries tag {manifest.TypeTag}, which does not match "
                + $"compiled type '{valueType.FullName}' at '{site.FullName}'."
        );
    }

    private static void CreateAggregateStringLeafForwarders(
        ModuleDefinition module,
        WeaveApi api,
        TypeDefinition owner,
        FieldDefinition synthetic,
        AggregateRootLeaf leaf
    )
    {
        if (leaf.ValueType.FullName != StringFullName)
        {
            throw new WeaverException(
                $"aggregate dynamic leaf '{leaf.StorageName}' is tagged string but compiled type is "
                    + $"'{leaf.ValueType.FullName}'."
            );
        }
        var scalar = new WovenField(
            owner,
            synthetic,
            0,
            0,
            ScriptFieldTagContract.String,
            FieldWeaveKind.StringDynamic,
            null,
            leaf.DynamicField!.HasInitializer
        )
        {
            StorageName = leaf.StorageName,
            FieldId = leaf.FieldId,
        };
        CreateAggregateScalarLeafMethods(module, api, owner, scalar, leaf);
    }
}
