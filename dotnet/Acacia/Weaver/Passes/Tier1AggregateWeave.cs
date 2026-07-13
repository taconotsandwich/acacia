using System.Collections.Generic;
using System.Linq;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private sealed class WovenAggregateField
    {
        public WovenAggregateField(
            string manifestTypeName,
            TypeDefinition declaringType,
            FieldDefinition field,
            ManifestAggregateField manifest,
            IReadOnlyList<AggregateRootLeaf> leaves,
            IReadOnlyList<AggregateNode> nodes)
        {
            ManifestTypeName = manifestTypeName;
            DeclaringType = declaringType;
            Field = field;
            Manifest = manifest;
            Leaves = leaves;
            Nodes = nodes;
        }

        public string ManifestTypeName { get; }
        public TypeDefinition DeclaringType { get; }
        public FieldDefinition Field { get; }
        public ManifestAggregateField Manifest { get; }
        public IReadOnlyList<AggregateRootLeaf> Leaves { get; }
        public IReadOnlyList<AggregateNode> Nodes { get; }
        public MethodDefinition Getter { get; set; } = null!;
        public MethodDefinition Setter { get; set; } = null!;
        public MethodDefinition ReferenceCaptureHelper { get; set; } = null!;
        public bool PreserveConstructorScratch { get; set; }
        public Dictionary<string, MethodDefinition> AtomicWritebacks { get; } =
            new(System.StringComparer.Ordinal);
    }

    private sealed class AggregateRootLeaf
    {
        public AggregateRootLeaf(
            string storageName,
            IReadOnlyList<ResolvedAggregateSegment> segments,
            ManifestField? fixedField,
            int fixedOffset,
            ManifestDynamicField? dynamicField)
        {
            StorageName = storageName;
            Segments = segments;
            FixedField = fixedField;
            FixedOffset = fixedOffset;
            DynamicField = dynamicField;
        }

        public string StorageName { get; }
        public uint FieldId { get; set; }
        public IReadOnlyList<ResolvedAggregateSegment> Segments { get; }
        public TypeReference ValueType => Segments[^1].ValueType;
        public ManifestField? FixedField { get; }
        public int FixedOffset { get; }
        public ManifestDynamicField? DynamicField { get; }
        public MethodDefinition Getter { get; set; } = null!;
        public MethodDefinition Setter { get; set; } = null!;
        public WovenArrayField? Array { get; set; }
        public WovenListField? List { get; set; }
        public WovenDictionaryField? Dictionary { get; set; }
        public WovenSetField? Set { get; set; }
        public WovenField? Scalar { get; set; }
        public MethodDefinition? CaptureElementEncoder { get; set; }
        public MethodDefinition? CaptureKeyEncoder { get; set; }
        public MethodDefinition? CaptureValueEncoder { get; set; }
    }

    private sealed record AggregateMutationRewrite(
        MethodDefinition Method,
        Instruction Root,
        WovenAggregateField Woven,
        ManagedAddressAnalysis Analysis,
        bool AddressRoot);

    private static Dictionary<FieldDefinition, WovenAggregateField> BuildAggregatePlan(
        ModuleDefinition module,
        IReadOnlyList<ManifestType> manifestTypes)
    {
        var plan = new Dictionary<FieldDefinition, WovenAggregateField>();

        foreach (ManifestType manifestType in manifestTypes)
        {
            TypeDefinition scriptType;
            try
            {
                scriptType = ResolveLocalManifestTypeDefinition(module, manifestType.FullName);
            }
            catch (WeaverException)
            {
                continue;
            }

            int[] offsets = ComputeLayout(manifestType.FixedFields);
            var fixedOffsets = new Dictionary<ManifestField, int>();
            for (int index = 0; index < manifestType.FixedFields.Count; index++)
            {
                fixedOffsets.Add(manifestType.FixedFields[index], offsets[index]);
            }

            var aggregateByPath = new Dictionary<string, ManifestAggregateField>(
                System.StringComparer.Ordinal);
            foreach (ManifestAggregateField aggregate in manifestType.AggregateFields)
            {
                string key = string.Join("\u001f", aggregate.MemberPath);
                if (!aggregateByPath.TryAdd(key, aggregate))
                {
                    throw new WeaverException(
                        $"ECS aggregate metadata for '{manifestType.FullName}' repeats memberPath " +
                        $"'{string.Join(".", aggregate.MemberPath)}'.");
                }
            }
            var consumedAggregatePaths = new HashSet<string>(System.StringComparer.Ordinal);
            var consumedFixedFields = new HashSet<ManifestField>();
            var consumedDynamicFields = new HashSet<ManifestDynamicField>();

            foreach (ManifestAggregateField rootManifest in manifestType.AggregateFields.Where(
                         aggregate => aggregate.MemberPath.Count == 1))
            {
                consumedAggregatePaths.Add(string.Join("\u001f", rootManifest.MemberPath));
                (TypeDefinition declaring, FieldDefinition definition)? located =
                    LocateField(scriptType, rootManifest.MemberPath[0]);
                if (located is null)
                {
                    throw new WeaverException(
                        $"ECS aggregate field '{rootManifest.Name}' on '{manifestType.FullName}' names " +
                        "a missing compiled root field.");
                }
                (TypeDefinition declaring, FieldDefinition rootField) = located.Value;
                if (declaring.Module != module)
                {
                    throw new WeaverException(
                        $"aggregate root '{rootField.FullName}' is inherited from another assembly; " +
                        "schema-v3 aggregate roots must be declared in the assembly being woven.");
                }
                ValidateAggregateNodeShape(rootField.FieldType, rootManifest, rootField.FullName);

                string rootName = rootManifest.MemberPath[0];
                var leaves = new List<AggregateRootLeaf>();
                var nodes = new Dictionary<string, AggregateNode>(System.StringComparer.Ordinal);

                foreach (ManifestField fixedField in manifestType.FixedFields.Where(field =>
                             IsNestedUnder(field.MemberPath, rootName)))
                {
                    consumedFixedFields.Add(fixedField);
                    IReadOnlyList<string> relativePath = fixedField.MemberPath.Skip(1).ToArray();
                    IReadOnlyList<ResolvedAggregateSegment> segments = ResolveAggregatePath(
                        module,
                        rootField.FieldType,
                        relativePath,
                        $"aggregate root '{rootField.FullName}' fixed leaf '{fixedField.Name}'");
                    if (fixedField.Tag == SerializedReferenceRidTypeTag)
                    {
                        _ = ClassifyAggregateFixedLeaf(
                            fixedField,
                            segments[^1].ValueType,
                            rootField);
                    }
                    AddAggregateNodes(nodes, segments);
                    leaves.Add(new AggregateRootLeaf(
                        fixedField.Name,
                        segments,
                        fixedField,
                        fixedOffsets[fixedField],
                        null)
                    {
                        FieldId = CanonicalFieldId(manifestType, fixedField.Name),
                    });
                }

                foreach (ManifestDynamicField dynamicField in manifestType.DynamicFields.Where(field =>
                             IsNestedUnder(field.MemberPath, rootName)))
                {
                    consumedDynamicFields.Add(dynamicField);
                    IReadOnlyList<string> relativePath = dynamicField.MemberPath.Skip(1).ToArray();
                    IReadOnlyList<ResolvedAggregateSegment> segments = ResolveAggregatePath(
                        module,
                        rootField.FieldType,
                        relativePath,
                        $"aggregate root '{rootField.FullName}' dynamic leaf '{dynamicField.Name}'");
                    if (ContainsSerializedReferenceRole(dynamicField))
                    {
                        ValidateAggregateDynamicReferenceLeafPlan(
                            module,
                            rootField,
                            dynamicField,
                            segments[^1].ValueType);
                    }
                    AddAggregateNodes(nodes, segments);
                    leaves.Add(new AggregateRootLeaf(
                        dynamicField.Name,
                        segments,
                        null,
                        0,
                        dynamicField)
                    {
                        FieldId = CanonicalFieldId(manifestType, dynamicField.Name),
                    });
                }

                if (leaves.Count == 0)
                {
                    throw new WeaverException(
                        $"aggregate root '{rootField.FullName}' has no flattened fixed or dynamic leaves.");
                }

                foreach (AggregateNode node in nodes.Values)
                {
                    string fullKey = rootName + "\u001f" + node.Key;
                    if (!aggregateByPath.TryGetValue(fullKey, out ManifestAggregateField? manifestNode))
                    {
                        throw new WeaverException(
                            $"aggregate root '{rootField.FullName}' is missing aggregateFields metadata " +
                            $"for nested aggregate path '{fullKey.Replace('\u001f', '.')}'; rebuild.");
                    }
                    consumedAggregatePaths.Add(fullKey);
                    ValidateAggregateNodeShape(
                        node.ValueType,
                        manifestNode,
                        $"{rootField.FullName}.{node.Key.Replace('\u001f', '.')}");
                }

                var candidate = new WovenAggregateField(
                    manifestType.FullName,
                    declaring,
                    rootField,
                    rootManifest,
                    leaves,
                    nodes.Values.OrderBy(node => node.Depth).ThenBy(node => node.Key).ToList());
                if (plan.TryGetValue(rootField, out WovenAggregateField? existing))
                {
                    if (!AggregatePlansEquivalent(existing, candidate))
                    {
                        throw new WeaverException(
                            $"inherited aggregate root '{rootField.FullName}' resolves to incompatible " +
                            $"flattened storage layouts in concrete scripts '{existing.ManifestTypeName}' " +
                            $"and '{manifestType.FullName}'. A single woven property cannot satisfy both.");
                    }
                    continue;
                }
                plan.Add(rootField, candidate);
            }

            ManifestAggregateField? staleAggregate = manifestType.AggregateFields.FirstOrDefault(
                aggregate => !consumedAggregatePaths.Contains(
                    string.Join("\u001f", aggregate.MemberPath)));
            if (staleAggregate is not null)
            {
                throw new WeaverException(
                    $"ECS aggregate metadata for '{manifestType.FullName}' contains stale or unreachable " +
                    $"memberPath '{string.Join(".", staleAggregate.MemberPath)}'. The generated manifest " +
                    "and compiled assembly are out of step; rebuild.");
            }

            ManifestField? orphanFixed = manifestType.FixedFields.FirstOrDefault(field =>
                field.MemberPath.Count > 1 && !consumedFixedFields.Contains(field));
            ManifestDynamicField? orphanDynamic = manifestType.DynamicFields.FirstOrDefault(field =>
                field.MemberPath.Count > 1 && !consumedDynamicFields.Contains(field));
            if (orphanFixed is not null || orphanDynamic is not null)
            {
                IReadOnlyList<string> orphanPath = orphanFixed?.MemberPath ?? orphanDynamic!.MemberPath;
                throw new WeaverException(
                    $"ECS flattened field '{string.Join(".", orphanPath)}' on '{manifestType.FullName}' " +
                    "has no reachable aggregate root metadata. The generated manifest and compiled " +
                    "assembly are out of step; rebuild.");
            }
        }

        return plan;
    }

    private static bool IsNestedUnder(IReadOnlyList<string> path, string rootName)
        => path.Count > 1 && path[0] == rootName;

    private static bool AggregatePlansEquivalent(
        WovenAggregateField left,
        WovenAggregateField right)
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
            if (first.StorageName != second.StorageName || first.FixedOffset != second.FixedOffset ||
                first.ValueType.FullName != second.ValueType.FullName ||
                !AggregateSegmentsEquivalent(first.Segments, second.Segments))
            {
                return false;
            }
            if (first.FixedField is ManifestField firstFixed &&
                second.FixedField is ManifestField secondFixed)
            {
                if (firstFixed.Size != secondFixed.Size || firstFixed.Align != secondFixed.Align ||
                    firstFixed.Tag != secondFixed.Tag)
                {
                    return false;
                }
                continue;
            }
            if (first.DynamicField is not ManifestDynamicField firstDynamic ||
                second.DynamicField is not ManifestDynamicField secondDynamic ||
                firstDynamic.Kind != secondDynamic.Kind ||
                firstDynamic.ValueTag != secondDynamic.ValueTag ||
                firstDynamic.ElementTag != secondDynamic.ElementTag ||
                firstDynamic.KeyTag != secondDynamic.KeyTag ||
                !AggregateLayoutsEquivalent(firstDynamic.ElementLayout, secondDynamic.ElementLayout) ||
                !AggregateLayoutsEquivalent(firstDynamic.KeyLayout, secondDynamic.KeyLayout) ||
                !AggregateLayoutsEquivalent(firstDynamic.ValueLayout, secondDynamic.ValueLayout))
            {
                return false;
            }
        }
        for (int index = 0; index < left.Nodes.Count; index++)
        {
            AggregateNode first = left.Nodes[index];
            AggregateNode second = right.Nodes[index];
            if (first.Key != second.Key || first.ParentKey != second.ParentKey ||
                first.ValueType.FullName != second.ValueType.FullName ||
                first.Segment.Field != second.Segment.Field)
            {
                return false;
            }
        }
        return true;
    }

    private static bool AggregateSegmentsEquivalent(
        IReadOnlyList<ResolvedAggregateSegment> left,
        IReadOnlyList<ResolvedAggregateSegment> right)
    {
        if (left.Count != right.Count)
        {
            return false;
        }
        for (int index = 0; index < left.Count; index++)
        {
            if (left[index].Field != right[index].Field ||
                left[index].OwnerType.FullName != right[index].OwnerType.FullName ||
                left[index].ValueType.FullName != right[index].ValueType.FullName)
            {
                return false;
            }
        }
        return true;
    }

    private static bool AggregateLayoutsEquivalent(
        IReadOnlyList<ManifestLayoutLeaf> left,
        IReadOnlyList<ManifestLayoutLeaf> right)
    {
        if (left.Count != right.Count)
        {
            return false;
        }
        for (int index = 0; index < left.Count; index++)
        {
            if (left[index].Tag != right[index].Tag ||
                !left[index].Path.SequenceEqual(right[index].Path, StringComparer.Ordinal))
            {
                return false;
            }
        }
        return true;
    }

    private static void ValidateAggregateNodeShape(
        TypeReference compiledType,
        ManifestAggregateField manifest,
        string site)
    {
        bool compiledValueType = IsValueType(compiledType);
        if (compiledValueType != manifest.IsValueType)
        {
            throw new WeaverException(
                $"aggregate metadata skew at '{site}': manifest type '{manifest.TypeName}' says " +
                $"isValueType={manifest.IsValueType}, but compiled type '{compiledType.FullName}' says " +
                $"isValueType={compiledValueType}.");
        }
        TypeDefinition? definition = SafeResolve(compiledType);
        if (definition is null || definition.IsEnum ||
            !definition.IsValueType && (definition.IsAbstract || definition.IsInterface))
        {
            throw new WeaverException(
                $"aggregate metadata at '{site}' resolves to unsupported compiled type " +
                $"'{compiledType.FullName}'. Aggregates must be concrete classes or non-enum structs.");
        }
        if (!definition.IsSerializable)
        {
            throw new WeaverException(
                $"aggregate metadata at '{site}' resolves to non-[Serializable] type " +
                $"'{compiledType.FullName}'.");
        }
    }

    private static IReadOnlyList<ResolvedAggregateSegment> ResolveAggregatePath(
        ModuleDefinition module,
        TypeReference rootType,
        IReadOnlyList<string> path,
        string site)
    {
        if (path.Count == 0)
        {
            throw new WeaverException($"{site} has an empty relative member path.");
        }
        TypeReference currentType = module.ImportReference(rootType);
        var segments = new List<ResolvedAggregateSegment>();
        foreach (string memberName in path)
        {
            (FieldDefinition Field, TypeReference OwnerType)? resolvedField =
                ResolveAggregateField(module, currentType, memberName);
            if (resolvedField is null)
            {
                throw new WeaverException(
                    $"{site} names missing instance field '{memberName}' on compiled type " +
                    $"'{currentType.FullName}' or its same-assembly serializable base chain.");
            }
            FieldDefinition field = resolvedField.Value.Field;
            TypeReference ownerType = resolvedField.Value.OwnerType;
            TypeDefinition definition = field.DeclaringType;
            if (field.IsInitOnly)
            {
                throw new WeaverException(
                    $"{site} reaches readonly field '{field.FullName}', which cannot be decomposed by value.");
            }
            if (field.DeclaringType.Module != module)
            {
                throw new WeaverException(
                    $"{site} reaches field '{field.FullName}' in another assembly; access helpers cannot " +
                    "be injected without widening that dependency's private fields.");
            }
            TypeReference valueType = CloseAggregateFieldType(
                module, field.FieldType, definition, ownerType);
            segments.Add(new ResolvedAggregateSegment(
                ownerType,
                field,
                valueType,
                EnsureAggregateAccessors(module, field)));
            currentType = valueType;
        }
        return segments;
    }

    private static void AddAggregateNodes(
        Dictionary<string, AggregateNode> nodes,
        IReadOnlyList<ResolvedAggregateSegment> segments)
    {
        for (int index = 0; index + 1 < segments.Count; index++)
        {
            string key = string.Join("\u001f", segments.Take(index + 1).Select(
                segment => segment.Field.Name));
            string parentKey = index == 0
                ? string.Empty
                : string.Join("\u001f", segments.Take(index).Select(
                    segment => segment.Field.Name));
            ResolvedAggregateSegment segment = segments[index];
            nodes.TryAdd(key, new AggregateNode(
                key, parentKey, index + 1, segment.ValueType, segment));
        }
    }

    private static (FieldDefinition Field, TypeReference OwnerType)? ResolveAggregateField(
        ModuleDefinition module,
        TypeReference startType,
        string fieldName)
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
                candidate.Name == fieldName && IsSerializedAggregateField(candidate));
            if (field is not null)
            {
                if (found is not null)
                {
                    throw new WeaverException(
                        $"aggregate member path segment '{fieldName}' is ambiguous: serialized " +
                        $"instance fields '{found.Value.Field.FullName}' and '{field.FullName}' hide " +
                        "one another across the same aggregate hierarchy.");
                }
                found = (field, currentType);
            }
            if (definition.BaseType is null ||
                definition.BaseType.FullName is "System.Object" or "System.ValueType")
            {
                return found;
            }
            TypeReference closedBase = CloseAggregateFieldType(
                module, definition.BaseType, definition, currentType);
            TypeDefinition? baseDefinition = SafeResolve(closedBase);
            if (baseDefinition is null || baseDefinition.Module != module)
            {
                throw new WeaverException(
                    $"aggregate type '{startType.FullName}' traverses base '{closedBase.FullName}' " +
                    "outside the assembly being woven; aggregate base fields require same-assembly " +
                    "access helpers.");
            }
            if (!baseDefinition.IsSerializable)
            {
                throw new WeaverException(
                    $"aggregate type '{startType.FullName}' traverses non-[Serializable] base " +
                    $"'{closedBase.FullName}'. Every aggregate base must be [Serializable].");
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
        return field.IsPublic || field.CustomAttributes.Any(attribute =>
            IsExactEngineType(
                attribute.AttributeType,
                "Acacia.Engine.SerializeFieldAttribute"));
    }

    private static void ValidateAggregateDynamicReferenceLeafPlan(
        ModuleDefinition module,
        FieldDefinition site,
        ManifestDynamicField manifest,
        TypeReference compiledType)
    {
        switch (manifest.Kind)
        {
            case DynamicArrayKind when compiledType is ArrayType { Rank: 1 } array:
                ValidateAggregateReferenceCollectionRole(
                    module,
                    site,
                    "element",
                    manifest.ElementTag,
                    array.ElementType,
                    manifest.ElementLayout,
                    manifest.ReferenceContract);
                return;
            case DynamicListKind when compiledType is GenericInstanceType list &&
                                      list.ElementType.FullName == ListOpenTypeFullName &&
                                      list.GenericArguments.Count == 1:
                ValidateAggregateReferenceCollectionRole(
                    module,
                    site,
                    "element",
                    manifest.ElementTag,
                    list.GenericArguments[0],
                    manifest.ElementLayout,
                    manifest.ReferenceContract);
                return;
            case DynamicSetKind when compiledType is GenericInstanceType set &&
                                     set.ElementType.FullName == HashSetOpenTypeFullName &&
                                     set.GenericArguments.Count == 1:
                ValidateAggregateReferenceCollectionRole(
                    module,
                    site,
                    "element",
                    manifest.ElementTag,
                    set.GenericArguments[0],
                    manifest.ElementLayout,
                    manifest.ReferenceContract);
                return;
            case DynamicDictionaryKind when compiledType is GenericInstanceType dictionary &&
                                            dictionary.ElementType.FullName == DictionaryOpenTypeFullName &&
                                            dictionary.GenericArguments.Count == 2:
                ValidateAggregateReferenceCollectionRole(
                    module,
                    site,
                    "key",
                    manifest.KeyTag,
                    dictionary.GenericArguments[0],
                    manifest.KeyLayout,
                    referenceContract: null);
                ValidateAggregateReferenceCollectionRole(
                    module,
                    site,
                    "value",
                    manifest.ValueTag,
                    dictionary.GenericArguments[1],
                    manifest.ValueLayout,
                    manifest.ReferenceContract);
                return;
            default:
                throw new WeaverException(
                    $"aggregate dynamic reference leaf '{manifest.Name}' has compiled type " +
                    $"'{compiledType.FullName}' incompatible with dynamic kind {manifest.Kind}.");
        }
    }

    private static void ValidateAggregateReferenceCollectionRole(
        ModuleDefinition module,
        FieldDefinition site,
        string role,
        byte tag,
        TypeReference compiledType,
        IReadOnlyList<ManifestLayoutLeaf> layout,
        ManifestReferenceContract? referenceContract)
    {
        _ = ValidateAggregateRole(module, site, role, tag, compiledType, layout);
        _ = ClassifyElement(tag, compiledType, site, referenceContract);
    }

    private static void CreateAggregateField(
        ModuleDefinition module,
        WeaveApi api,
        WovenAggregateField woven)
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
            module.ImportReference(field.FieldType));
        EmitAggregateRootGetter(module, getter, woven);
        woven.DeclaringType.Methods.Add(getter);
        woven.Getter = getter;

        var setter = new MethodDefinition(
            "set_" + field.Name,
            visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        setter.Parameters.Add(new ParameterDefinition(
            "value", ParameterAttributes.None, module.ImportReference(field.FieldType)));
        EmitAggregateRootSetter(module, api, setter, woven);
        woven.DeclaringType.Methods.Add(setter);
        woven.Setter = setter;

        var property = new PropertyDefinition(
            field.Name, PropertyAttributes.None, module.ImportReference(field.FieldType))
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
        AggregateRootLeaf leaf)
    {
        var synthetic = new FieldDefinition(
            leaf.StorageName,
            FieldAttributes.Private,
            module.ImportReference(leaf.ValueType));
        root.DeclaringType.Fields.Add(synthetic);
        try
        {
            if (leaf.FixedField is not null)
            {
                CreateAggregateFixedLeafForwarders(
                    module, api, root.DeclaringType, synthetic, leaf);
                return;
            }

            ManifestDynamicField dynamic = leaf.DynamicField!;
            switch (dynamic.Kind)
            {
                case DynamicScalarKind when dynamic.ValueTag == DynamicStringTypeTag:
                    CreateAggregateStringLeafForwarders(
                        module, api, root.DeclaringType, synthetic, leaf);
                    break;
                case DynamicArrayKind:
                    CreateAggregateArrayLeafForwarders(
                        module, api, root.DeclaringType, synthetic, leaf, dynamic);
                    break;
                case DynamicListKind:
                    CreateAggregateListLeafForwarders(
                        module, api, root.DeclaringType, synthetic, leaf, dynamic);
                    break;
                case DynamicDictionaryKind:
                    CreateAggregateDictionaryLeafForwarders(
                        module, api, root.DeclaringType, synthetic, leaf, dynamic);
                    break;
                case DynamicSetKind:
                    CreateAggregateSetLeafForwarders(
                        module, api, root.DeclaringType, synthetic, leaf, dynamic);
                    break;
                default:
                    throw new WeaverException(
                        $"aggregate dynamic leaf '{leaf.StorageName}' uses unsupported kind/tag " +
                        $"{dynamic.Kind}/{dynamic.ValueTag}.");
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
        AggregateRootLeaf leaf)
    {
        ManifestField manifest = leaf.FixedField!;
        (FieldWeaveKind kind, TypeReference? referenceType) =
            ClassifyAggregateFixedLeaf(manifest, leaf.ValueType, synthetic);
        var scalar = new WovenField(
            owner,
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
        CreateAggregateScalarLeafMethods(module, api, owner, scalar, leaf);
    }

    private static (FieldWeaveKind Kind, TypeReference? ReferenceType)
        ClassifyAggregateFixedLeaf(
            ManifestField manifest,
            TypeReference valueType,
            FieldDefinition site)
    {
        if (manifest.Tag <= MaxLegacyValueTypeTag ||
            manifest.Tag is >= FirstExtendedValueTypeTag and <= LastExtendedValueTypeTag)
        {
            byte? compiledTag = ScalarTagForType(valueType);
            if (compiledTag != manifest.Tag)
            {
                throw new WeaverException(
                    $"aggregate fixed leaf '{manifest.Name}' carries tag {manifest.Tag}, but compiled " +
                    $"type '{valueType.FullName}' maps to " +
                    $"{(compiledTag is null ? "no scalar tag" : $"tag {compiledTag.Value}")}.");
            }
            ValidateFixedStorageShape(manifest, site.FullName);
            return (FieldWeaveKind.Value, null);
        }
        if (manifest.Tag == AssetRefTypeTag && valueType is GenericInstanceType asset &&
            IsExactEngineType(asset.ElementType, AssetRefOpenTypeName) &&
            asset.GenericArguments.Count == 1)
        {
            ValidateFixedStorageShape(manifest, site.FullName);
            return (FieldWeaveKind.AssetRef, asset.GenericArguments[0]);
        }
        if (manifest.Tag == WorldRefTypeTag && InheritsFrom(valueType, NodeFullName))
        {
            ValidateFixedStorageShape(manifest, site.FullName);
            return (FieldWeaveKind.NodeRef, valueType);
        }
        if (manifest.Tag == WorldRefTypeTag && InheritsFrom(valueType, ComponentFullName))
        {
            ValidateFixedStorageShape(manifest, site.FullName);
            return (FieldWeaveKind.ComponentRef, valueType);
        }
        if (manifest.Tag == SerializedReferenceRidTypeTag)
        {
            ValidateCompiledReferenceContract(
                valueType,
                manifest.ReferenceContract,
                $"aggregate fixed leaf '{manifest.Name}'");
            ValidateFixedStorageShape(manifest, site.FullName);
            return (FieldWeaveKind.SerializedReference, valueType);
        }
        throw new WeaverException(
            $"aggregate fixed leaf '{manifest.Name}' carries tag {manifest.Tag}, which does not match " +
            $"compiled type '{valueType.FullName}' at '{site.FullName}'.");
    }

    private static void CreateAggregateStringLeafForwarders(
        ModuleDefinition module,
        WeaveApi api,
        TypeDefinition owner,
        FieldDefinition synthetic,
        AggregateRootLeaf leaf)
    {
        if (leaf.ValueType.FullName != StringFullName)
        {
            throw new WeaverException(
                $"aggregate dynamic leaf '{leaf.StorageName}' is tagged string but compiled type is " +
                $"'{leaf.ValueType.FullName}'.");
        }
        var scalar = new WovenField(
            owner,
            synthetic,
            0,
            0,
            DynamicStringTypeTag,
            FieldWeaveKind.StringDynamic,
            null,
            leaf.DynamicField!.HasInitializer)
        {
            StorageName = leaf.StorageName,
            FieldId = leaf.FieldId,
        };
        CreateAggregateScalarLeafMethods(module, api, owner, scalar, leaf);
    }

    private static void CreateAggregateScalarLeafMethods(
        ModuleDefinition module,
        WeaveApi api,
        TypeDefinition owner,
        WovenField scalar,
        AggregateRootLeaf leaf)
    {
        string safeName = SafeGeneratedIdentifier(leaf.StorageName);
        if (scalar.Kind == FieldWeaveKind.StringDynamic)
        {
            var cache = new FieldDefinition(
                $"<{safeName}>k__AggregateStringCache",
                FieldAttributes.Private,
                api.ScriptStringFieldCache);
            owner.Fields.Add(cache);
            scalar.CacheField = cache;
        }

        var getter = new MethodDefinition(
            $"<{safeName}>k__AggregateLeafGet",
            MethodAttributes.Private | MethodAttributes.HideBySig,
            module.ImportReference(leaf.ValueType));
        EmitGetterBody(module, api, getter, scalar);
        owner.Methods.Add(getter);
        scalar.Getter = getter;
        leaf.Getter = getter;

        var setter = new MethodDefinition(
            $"<{safeName}>k__AggregateLeafSet",
            MethodAttributes.Private | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        setter.Parameters.Add(new ParameterDefinition(
            "value", ParameterAttributes.None, module.ImportReference(leaf.ValueType)));
        EmitSetterBody(module, api, setter, scalar);
        owner.Methods.Add(setter);
        scalar.Setter = setter;
        leaf.Setter = setter;
        leaf.Scalar = scalar;
    }

    private static void CreateAggregateArrayLeafForwarders(
        ModuleDefinition module,
        WeaveApi api,
        TypeDefinition owner,
        FieldDefinition synthetic,
        AggregateRootLeaf leaf,
        ManifestDynamicField manifest)
    {
        if (leaf.ValueType is not ArrayType array || array.Rank != 1)
        {
            throw new WeaverException(
                $"aggregate dynamic array leaf '{leaf.StorageName}' has compiled type " +
                $"'{leaf.ValueType.FullName}', not a single-dimension array.");
        }
        TypeReference elementType = module.ImportReference(array.ElementType);
        AggregateRoleCodec? codec = ValidateAggregateRole(
            module, synthetic, "element", manifest.ElementTag, elementType, manifest.ElementLayout);
        ValidateScalarCollectionType(
            synthetic, "array", "element", manifest.ElementTag, elementType);
        (ElementMarshalKind kind, TypeReference refType) =
            ClassifyElement(
                manifest.ElementTag,
                elementType,
                synthetic,
                manifest.ReferenceContract);
        var field = new WovenArrayField(
            owner,
            synthetic,
            manifest.ElementTag,
            elementType,
            kind,
            module.ImportReference(refType),
            manifest.HasInitializer)
        {
            AggregateCodec = codec,
            FieldId = leaf.FieldId,
        };
        CreateArrayForwarders(module, api, field);
        leaf.Array = field;
        leaf.Setter = field.SetAll;
        leaf.Getter = CreateAggregateArraySnapshotGetter(module, api, owner, leaf, field);
    }

    private static void CreateAggregateListLeafForwarders(
        ModuleDefinition module,
        WeaveApi api,
        TypeDefinition owner,
        FieldDefinition synthetic,
        AggregateRootLeaf leaf,
        ManifestDynamicField manifest)
    {
        if (leaf.ValueType is not GenericInstanceType list ||
            list.ElementType.FullName != ListOpenTypeFullName || list.GenericArguments.Count != 1)
        {
            throw new WeaverException(
                $"aggregate dynamic list leaf '{leaf.StorageName}' has compiled type " +
                $"'{leaf.ValueType.FullName}', not List<T>.");
        }
        TypeReference elementType = module.ImportReference(list.GenericArguments[0]);
        AggregateRoleCodec? codec = ValidateAggregateRole(
            module, synthetic, "element", manifest.ElementTag, elementType, manifest.ElementLayout);
        ValidateScalarCollectionType(
            synthetic, "list", "element", manifest.ElementTag, elementType);
        (ElementMarshalKind kind, TypeReference _) =
            ClassifyElement(
                manifest.ElementTag,
                elementType,
                synthetic,
                manifest.ReferenceContract);
        var field = new WovenListField(
            owner,
            synthetic,
            manifest.ElementTag,
            elementType,
            kind,
            manifest.HasInitializer)
        {
            AggregateCodec = codec,
            FieldId = leaf.FieldId,
        };
        CreateListForwarders(module, api, field);
        leaf.List = field;
        leaf.Setter = field.SetAll;
        leaf.Getter = CreateAggregateCollectionSnapshotGetter(
            module, api, owner, leaf, field.ShimGetter, DynamicListKind);
    }

    private static void CreateAggregateDictionaryLeafForwarders(
        ModuleDefinition module,
        WeaveApi api,
        TypeDefinition owner,
        FieldDefinition synthetic,
        AggregateRootLeaf leaf,
        ManifestDynamicField manifest)
    {
        if (leaf.ValueType is not GenericInstanceType dictionary ||
            dictionary.ElementType.FullName != DictionaryOpenTypeFullName ||
            dictionary.GenericArguments.Count != 2)
        {
            throw new WeaverException(
                $"aggregate dynamic dictionary leaf '{leaf.StorageName}' has compiled type " +
                $"'{leaf.ValueType.FullName}', not Dictionary<TKey,TValue>.");
        }
        TypeReference keyType = module.ImportReference(dictionary.GenericArguments[0]);
        TypeReference valueType = module.ImportReference(dictionary.GenericArguments[1]);
        AggregateRoleCodec? keyCodec = ValidateAggregateRole(
            module, synthetic, "key", manifest.KeyTag, keyType, manifest.KeyLayout);
        AggregateRoleCodec? valueCodec = ValidateAggregateRole(
            module, synthetic, "value", manifest.ValueTag, valueType, manifest.ValueLayout);
        if (manifest.KeyTag != AggregateCollectionTypeTag && ScalarTagForType(keyType) != manifest.KeyTag)
        {
            throw new WeaverException(
                $"aggregate dictionary leaf '{leaf.StorageName}' key tag/type skew.");
        }
        ValidateScalarCollectionType(
            synthetic, "dictionary", "value", manifest.ValueTag, valueType);
        (ElementMarshalKind keyKind, TypeReference _) =
            ClassifyElement(manifest.KeyTag, keyType, synthetic);
        (ElementMarshalKind valueKind, TypeReference _) =
            ClassifyElement(
                manifest.ValueTag,
                valueType,
                synthetic,
                manifest.ReferenceContract);
        var field = new WovenDictionaryField(
            owner,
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
            FieldId = leaf.FieldId,
        };
        CreateDictionaryForwarders(module, api, field);
        leaf.Dictionary = field;
        leaf.Setter = field.SetAll;
        leaf.Getter = CreateAggregateCollectionSnapshotGetter(
            module, api, owner, leaf, field.ShimGetter, DynamicDictionaryKind);
    }

    private static void CreateAggregateSetLeafForwarders(
        ModuleDefinition module,
        WeaveApi api,
        TypeDefinition owner,
        FieldDefinition synthetic,
        AggregateRootLeaf leaf,
        ManifestDynamicField manifest)
    {
        if (leaf.ValueType is not GenericInstanceType set ||
            set.ElementType.FullName != HashSetOpenTypeFullName || set.GenericArguments.Count != 1)
        {
            throw new WeaverException(
                $"aggregate dynamic set leaf '{leaf.StorageName}' has compiled type " +
                $"'{leaf.ValueType.FullName}', not HashSet<T>.");
        }
        TypeReference elementType = module.ImportReference(set.GenericArguments[0]);
        AggregateRoleCodec? codec = ValidateAggregateRole(
            module, synthetic, "element", manifest.ElementTag, elementType, manifest.ElementLayout);
        ValidateScalarCollectionType(
            synthetic, "set", "element", manifest.ElementTag, elementType);
        (ElementMarshalKind kind, TypeReference _) =
            ClassifyElement(
                manifest.ElementTag,
                elementType,
                synthetic,
                manifest.ReferenceContract);
        var field = new WovenSetField(
            owner,
            synthetic,
            manifest.ElementTag,
            elementType,
            kind,
            manifest.HasInitializer)
        {
            AggregateCodec = codec,
            FieldId = leaf.FieldId,
        };
        CreateSetForwarders(module, api, field);
        leaf.Set = field;
        leaf.Setter = field.SetAll;
        leaf.Getter = CreateAggregateCollectionSnapshotGetter(
            module, api, owner, leaf, field.ShimGetter, DynamicSetKind);
    }

    private static MethodDefinition CreateAggregateArraySnapshotGetter(
        ModuleDefinition module,
        WeaveApi api,
        TypeDefinition owner,
        AggregateRootLeaf leaf,
        WovenArrayField field)
    {
        string safeName = SafeGeneratedIdentifier(leaf.StorageName);
        var getter = new MethodDefinition(
            $"<{safeName}>k__AggregateArraySnapshot",
            MethodAttributes.Private | MethodAttributes.HideBySig,
            module.ImportReference(leaf.ValueType));
        getter.Body.InitLocals = true;
        var length = new VariableDefinition(module.TypeSystem.Int32);
        var index = new VariableDefinition(module.TypeSystem.Int32);
        var result = new VariableDefinition(module.ImportReference(leaf.ValueType));
        getter.Body.Variables.Add(length);
        getter.Body.Variables.Add(index);
        getter.Body.Variables.Add(result);

        ILProcessor il = getter.Body.GetILProcessor();
        var nonNull = Instruction.Create(OpCodes.Nop);
        var loopCheck = Instruction.Create(OpCodes.Nop);
        var loopBody = Instruction.Create(OpCodes.Nop);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, checked((int)leaf.FieldId));
        il.Emit(OpCodes.Ldstr, leaf.StorageName);
        il.Emit(OpCodes.Call, api.IsDynamicCollectionNull);
        il.Emit(OpCodes.Brfalse, nonNull);
        il.Emit(OpCodes.Ldnull);
        il.Emit(OpCodes.Ret);
        il.Append(nonNull);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Call, field.Length);
        il.Emit(OpCodes.Stloc, length);
        il.Emit(OpCodes.Ldloc, length);
        il.Emit(OpCodes.Newarr, field.ElementType);
        il.Emit(OpCodes.Stloc, result);
        il.Emit(OpCodes.Ldc_I4_0);
        il.Emit(OpCodes.Stloc, index);
        il.Emit(OpCodes.Br, loopCheck);
        il.Append(loopBody);
        il.Emit(OpCodes.Ldloc, result);
        il.Emit(OpCodes.Ldloc, index);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldloc, index);
        il.Emit(OpCodes.Call, field.Getter);
        il.Emit(OpCodes.Stelem_Any, field.ElementType);
        il.Emit(OpCodes.Ldloc, index);
        il.Emit(OpCodes.Ldc_I4_1);
        il.Emit(OpCodes.Add);
        il.Emit(OpCodes.Stloc, index);
        il.Append(loopCheck);
        il.Emit(OpCodes.Ldloc, index);
        il.Emit(OpCodes.Ldloc, length);
        il.Emit(OpCodes.Blt, loopBody);
        il.Emit(OpCodes.Ldloc, result);
        il.Emit(OpCodes.Ret);
        owner.Methods.Add(getter);
        return getter;
    }

    private static MethodDefinition CreateAggregateCollectionSnapshotGetter(
        ModuleDefinition module,
        WeaveApi api,
        TypeDefinition owner,
        AggregateRootLeaf leaf,
        MethodDefinition shimGetter,
        int kind)
    {
        string safeName = SafeGeneratedIdentifier(leaf.StorageName);
        var getter = new MethodDefinition(
            $"<{safeName}>k__AggregateCollectionSnapshot",
            MethodAttributes.Private | MethodAttributes.HideBySig,
            module.ImportReference(leaf.ValueType));
        ILProcessor il = getter.Body.GetILProcessor();
        var nonNull = Instruction.Create(OpCodes.Nop);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, checked((int)leaf.FieldId));
        il.Emit(OpCodes.Ldstr, leaf.StorageName);
        il.Emit(OpCodes.Call, api.IsDynamicCollectionNull);
        il.Emit(OpCodes.Brfalse, nonNull);
        il.Emit(OpCodes.Ldnull);
        il.Emit(OpCodes.Ret);
        il.Append(nonNull);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Call, shimGetter);

        MethodReference constructor = AggregateCollectionCopyConstructor(
            module, leaf.ValueType, kind, leaf.StorageName);
        il.Emit(OpCodes.Newobj, constructor);
        il.Emit(OpCodes.Ret);
        owner.Methods.Add(getter);
        return getter;
    }

    private static MethodReference AggregateCollectionCopyConstructor(
        ModuleDefinition module,
        TypeReference closedType,
        int kind,
        string site)
    {
        string parameterOpenType = kind switch
        {
            DynamicListKind or DynamicSetKind => "System.Collections.Generic.IEnumerable`1",
            DynamicDictionaryKind => "System.Collections.Generic.IDictionary`2",
            _ => throw new WeaverException(
                $"unsupported aggregate collection snapshot kind {kind} for '{site}'."),
        };
        TypeDefinition definition = SafeResolve(closedType)
            ?? throw new WeaverException(
                $"cannot resolve aggregate collection type '{closedType.FullName}' for '{site}'.");
        MethodDefinition? constructor = definition.Methods.FirstOrDefault(method =>
            method.IsConstructor && !method.IsStatic && method.Parameters.Count == 1 &&
            method.Parameters[0].ParameterType is GenericInstanceType parameter &&
            parameter.ElementType.FullName == parameterOpenType);
        if (constructor is null)
        {
            throw new WeaverException(
                $"aggregate collection type '{closedType.FullName}' has no canonical copy " +
                $"constructor accepting '{parameterOpenType}' for '{site}'.");
        }
        return CloseAggregateHostMethod(module, constructor, closedType);
    }

    private static MethodReference CloseAggregateHostMethod(
        ModuleDefinition module,
        MethodDefinition method,
        TypeReference closedOwner)
    {
        MethodReference imported = module.ImportReference(method);
        var reference = new MethodReference(
            imported.Name,
            imported.ReturnType,
            module.ImportReference(closedOwner))
        {
            HasThis = imported.HasThis,
            ExplicitThis = imported.ExplicitThis,
            CallingConvention = imported.CallingConvention,
        };
        foreach (ParameterDefinition parameter in imported.Parameters)
        {
            reference.Parameters.Add(new ParameterDefinition(parameter.ParameterType));
        }
        return reference;
    }

    private static void EmitAggregateRootGetter(
        ModuleDefinition module,
        MethodDefinition getter,
        WovenAggregateField woven)
    {
        getter.Body.InitLocals = true;
        var root = new VariableDefinition(module.ImportReference(woven.Field.FieldType));
        getter.Body.Variables.Add(root);
        var nodeLocals = CreateAggregateNodeLocals(module, getter, woven.Nodes);
        ILProcessor il = getter.Body.GetILProcessor();

        EmitInitializeAggregateLocal(module, il, root, woven.Field.FieldType);
        foreach (AggregateNode node in woven.Nodes)
        {
            EmitInitializeAggregateLocal(module, il, nodeLocals[node.Key], node.ValueType);
        }

        foreach (AggregateRootLeaf leaf in woven.Leaves)
        {
            ResolvedAggregateSegment terminal = leaf.Segments[^1];
            VariableDefinition parent = AggregateLeafParentLocal(root, nodeLocals, leaf.Segments);
            EmitLoadAggregateReceiver(il, parent, terminal.OwnerType);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Call, leaf.Getter);
            il.Emit(OpCodes.Call, CloseAggregateAccessor(
                module, terminal.Accessors.Setter, terminal.OwnerType));
        }

        AssembleAggregateNodes(module, il, root, nodeLocals, woven.Nodes);
        il.Emit(OpCodes.Ldloc, root);
        il.Emit(OpCodes.Ret);
    }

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

    private static void EmitLoadAggregateRootLeafValue(
        ModuleDefinition module,
        ILProcessor il,
        VariableDefinition root,
        IReadOnlyDictionary<string, VariableDefinition> nodeLocals,
        AggregateRootLeaf leaf)
    {
        ResolvedAggregateSegment terminal = leaf.Segments[^1];
        VariableDefinition parent = AggregateLeafParentLocal(root, nodeLocals, leaf.Segments);
        EmitLoadAggregateField(module, il, parent, terminal);
    }

    private static void EmitRequiredAggregateEncodeDelegate(
        ModuleDefinition module,
        ILProcessor il,
        AggregateRoleCodec? codec,
        TypeReference valueType)
    {
        if (codec is null)
        {
            throw new WeaverException(
                $"aggregate staging for '{valueType.FullName}' is missing its encoder.");
        }
        EmitAggregateCodecDelegate(
            module,
            il,
            codec.Encode,
            valueType,
            new ArrayType(module.TypeSystem.Byte));
    }

    private static Dictionary<string, VariableDefinition> CreateAggregateNodeLocals(
        ModuleDefinition module,
        MethodDefinition method,
        IReadOnlyList<AggregateNode> nodes)
    {
        var result = new Dictionary<string, VariableDefinition>(System.StringComparer.Ordinal);
        foreach (AggregateNode node in nodes)
        {
            var local = new VariableDefinition(module.ImportReference(node.ValueType));
            method.Body.Variables.Add(local);
            result.Add(node.Key, local);
        }
        return result;
    }

    private static void EmitInitializeAggregateLocal(
        ModuleDefinition module,
        ILProcessor il,
        VariableDefinition local,
        TypeReference type)
    {
        if (IsValueType(type))
        {
            TypeDefinition? definition = SafeResolve(type);
            MethodDefinition? constructor = definition?.Methods.FirstOrDefault(method =>
                method.IsConstructor && !method.IsStatic && method.Parameters.Count == 0);
            if (constructor is not null)
            {
                il.Emit(OpCodes.Newobj, CloseAggregateHostMethod(module, constructor, type));
                il.Emit(OpCodes.Stloc, local);
            }
            else
            {
                il.Emit(OpCodes.Ldloca, local);
                il.Emit(OpCodes.Initobj, type);
            }
        }
        else
        {
            EmitCreateAggregateClass(module, il, type);
            il.Emit(OpCodes.Stloc, local);
        }
    }

    private static VariableDefinition AggregateLeafParentLocal(
        VariableDefinition root,
        IReadOnlyDictionary<string, VariableDefinition> nodes,
        IReadOnlyList<ResolvedAggregateSegment> segments)
    {
        if (segments.Count == 1)
        {
            return root;
        }
        string key = string.Join("\u001f", segments.Take(segments.Count - 1).Select(
            segment => segment.Field.Name));
        return nodes[key];
    }

    private static void AssembleAggregateNodes(
        ModuleDefinition module,
        ILProcessor il,
        VariableDefinition root,
        IReadOnlyDictionary<string, VariableDefinition> nodeLocals,
        IReadOnlyList<AggregateNode> nodes)
    {
        foreach (AggregateNode node in nodes.OrderByDescending(candidate => candidate.Depth))
        {
            VariableDefinition parent = node.ParentKey.Length == 0
                ? root
                : nodeLocals[node.ParentKey];
            EmitLoadAggregateReceiver(il, parent, node.Segment.OwnerType);
            il.Emit(OpCodes.Ldloc, nodeLocals[node.Key]);
            il.Emit(OpCodes.Call, CloseAggregateAccessor(
                module, node.Segment.Accessors.Setter, node.Segment.OwnerType));
        }
    }

    private static void EmitNormalizeAndRejectAggregateClass(
        ModuleDefinition module,
        ILProcessor il,
        VariableDefinition local,
        TypeReference type,
        string site)
    {
        var nonNull = Instruction.Create(OpCodes.Nop);
        var exact = Instruction.Create(OpCodes.Nop);
        il.Emit(OpCodes.Ldloc, local);
        il.Emit(OpCodes.Brtrue, nonNull);
        EmitCreateAggregateClass(module, il, type);
        il.Emit(OpCodes.Stloc, local);
        il.Emit(OpCodes.Br, exact);
        il.Append(nonNull);
        il.Emit(OpCodes.Ldloc, local);
        il.Emit(OpCodes.Callvirt, module.ImportReference(
            typeof(object).GetMethod(nameof(object.GetType), Type.EmptyTypes)!));
        il.Emit(OpCodes.Ldtoken, type);
        il.Emit(OpCodes.Call, module.ImportReference(
            typeof(Type).GetMethod(
                nameof(Type.GetTypeFromHandle), new[] { typeof(RuntimeTypeHandle) })!));
        il.Emit(OpCodes.Ceq);
        il.Emit(OpCodes.Brtrue, exact);
        il.Emit(OpCodes.Ldstr,
            $"aggregate field '{site}' rejects runtime subtypes of '{type.FullName}'.");
        il.Emit(OpCodes.Newobj, module.ImportReference(
            typeof(InvalidOperationException).GetConstructor(new[] { typeof(string) })!));
        il.Emit(OpCodes.Throw);
        il.Append(exact);
    }

    private static List<AggregateMutationRewrite> PlanAggregateMutations(
        IReadOnlyList<MethodDefinition> methods,
        IReadOnlyDictionary<FieldDefinition, WovenAggregateField> plan)
    {
        var rewrites = new List<AggregateMutationRewrite>();
        var diagnostics = new List<string>();
        foreach (MethodDefinition method in methods)
        {
            HashSet<Instruction> boundaries = CollectBranchTargets(method);
            foreach (Instruction instruction in method.Body.Instructions)
            {
                if (instruction.Operand is not FieldReference reference ||
                    reference.Resolve() is not FieldDefinition definition ||
                    !plan.TryGetValue(definition, out WovenAggregateField? woven))
                {
                    continue;
                }
                if (woven.PreserveConstructorScratch &&
                    method.IsConstructor &&
                    !method.IsStatic &&
                    method.DeclaringType == woven.Field.DeclaringType)
                {
                    continue;
                }

                bool addressRoot = instruction.OpCode == OpCodes.Ldflda;
                bool classValueRoot = instruction.OpCode == OpCodes.Ldfld &&
                                      !IsValueType(woven.Field.FieldType);
                if (!addressRoot && !classValueRoot)
                {
                    continue;
                }
                if (classValueRoot && NextNonNop(instruction)?.OpCode == OpCodes.Ret)
                {
                    continue;
                }

                ManagedAddressAnalysis analysis = AnalyzeManagedAddressUse(
                    method,
                    instruction,
                    woven.Field.FieldType,
                    boundaries,
                    allowWholeValueMutableCalls: true,
                    allowReferenceValueConsumption: classValueRoot);
                if (analysis.Error is not null)
                {
                    if (classValueRoot && IsBenignAggregateValueReadFailure(
                            method, woven.Field, analysis, boundaries))
                    {
                        continue;
                    }
                    diagnostics.Add(
                        $"  {woven.Field.FullName} (aggregate): {analysis.Error} in " +
                        $"'{method.FullName}' at IL_{(analysis.ErrorAt ?? instruction).Offset:x4}");
                    continue;
                }
                if (analysis.WritePaths.Count == 0)
                {
                    if (addressRoot)
                    {
                        rewrites.Add(new AggregateMutationRewrite(
                            method, instruction, woven, analysis, addressRoot));
                    }
                    continue;
                }
                rewrites.Add(new AggregateMutationRewrite(
                    method, instruction, woven, analysis, addressRoot));
            }
        }

        if (diagnostics.Count > 0)
        {
            throw new WeaverException(
                "an aggregate ECS-backed field mutation cannot be woven safely. Aggregate mutations " +
                "must be straight-line, bounded, non-escaping read/modify/write regions. Sites:\n" +
                string.Join("\n", diagnostics));
        }
        return rewrites;
    }

    private static Instruction? NextNonNop(Instruction instruction)
    {
        for (Instruction? current = instruction.Next; current is not null; current = current.Next)
        {
            if (current.OpCode != OpCodes.Nop)
            {
                return current;
            }
        }
        return null;
    }

    private static bool IsBenignAggregateValueReadFailure(
        MethodDefinition method,
        FieldDefinition rootField,
        ManagedAddressAnalysis analysis,
        HashSet<Instruction> boundaries)
    {
        if (analysis.ErrorAt?.OpCode == OpCodes.Pop)
        {
            return true;
        }

        VariableDefinition? local = analysis.ErrorAt is null
            ? null
            : StoreLocal(method, analysis.ErrorAt);
        if (local is null)
        {
            return false;
        }

        return AggregateLocalUsesAreBenign(
            method,
            local,
            analysis.ErrorAt!,
            rootField,
            boundaries,
            new HashSet<VariableDefinition>());
    }

    private static bool AggregateLocalUsesAreBenign(
        MethodDefinition method,
        VariableDefinition local,
        Instruction storedAt,
        FieldDefinition rootField,
        HashSet<Instruction> boundaries,
        HashSet<VariableDefinition> activeLocals)
    {
        if (!activeLocals.Add(local))
        {
            return false;
        }

        for (Instruction? current = storedAt.Next;
             current is not null;
             current = current.Next)
        {
            if (ReferenceEquals(StoreLocal(method, current), local))
            {
                break;
            }
            if (LoadsLocalAddress(current, local))
            {
                return false;
            }
            if (!LoadsLocalValue(method, current, local))
            {
                continue;
            }
            if (IsAggregateLocalWritebackLoad(current, rootField))
            {
                continue;
            }

            ManagedAddressAnalysis use = AnalyzeManagedAddressUse(
                method,
                current,
                rootField.FieldType,
                boundaries,
                allowWholeValueMutableCalls: true,
                allowReferenceValueConsumption: true);
            if (use.WritePaths.Count != 0 &&
                !HasAggregateLocalWritebackAfter(method, local, use.Sink!, rootField))
            {
                return false;
            }
            if (use.Error is not null)
            {
                VariableDefinition? copiedLocal = use.ErrorAt is null
                    ? null
                    : StoreLocal(method, use.ErrorAt);
                if (copiedLocal is not null)
                {
                    if (copiedLocal.VariableType is ByReferenceType ||
                        !AggregateLocalUsesAreBenign(
                            method,
                            copiedLocal,
                            use.ErrorAt!,
                            rootField,
                            boundaries,
                            activeLocals))
                    {
                        return false;
                    }
                    continue;
                }
                if (AggregateFailedLocalUseMayMutate(
                        method,
                        current,
                        use.ErrorAt!,
                        use.Error,
                        local,
                        rootField,
                        boundaries))
                {
                    return false;
                }
            }
        }
        activeLocals.Remove(local);
        return true;
    }

    private static bool IsAggregateLocalWritebackLoad(
        Instruction load,
        FieldDefinition rootField)
    {
        Instruction? next = NextNonNop(load);
        return next?.OpCode == OpCodes.Stfld &&
               next.Operand is FieldReference reference &&
               reference.Resolve() == rootField;
    }

    private static bool HasAggregateLocalWritebackAfter(
        MethodDefinition method,
        VariableDefinition local,
        Instruction after,
        FieldDefinition rootField)
    {
        for (Instruction? current = after.Next; current is not null; current = current.Next)
        {
            if (ReferenceEquals(StoreLocal(method, current), local))
            {
                return false;
            }
            if (LoadsLocalValue(method, current, local) &&
                IsAggregateLocalWritebackLoad(current, rootField))
            {
                return true;
            }
        }
        return false;
    }

    private static bool AggregateFailedLocalUseMayMutate(
        MethodDefinition method,
        Instruction load,
        Instruction errorAt,
        string error,
        VariableDefinition local,
        FieldDefinition rootField,
        HashSet<Instruction> boundaries)
    {
        if (errorAt.OpCode.Code is Code.Call or Code.Callvirt)
        {
            return true;
        }
        if (error == "aggregate reference branches while another alias remains live" &&
            errorAt.Operand is Instruction branchTarget && branchTarget.Previous is not null)
        {
            var branchBoundaries = new HashSet<Instruction>(boundaries);
            branchBoundaries.Remove(branchTarget);
            ManagedAddressAnalysis branchUse = AnalyzeManagedAddressUse(
                method,
                branchTarget.Previous,
                rootField.FieldType,
                branchBoundaries,
                allowWholeValueMutableCalls: true,
                allowReferenceValueConsumption: true);
            return branchUse.WritePaths.Count != 0 || branchUse.Error is not null &&
                IsAggregateMutationSink(branchUse.ErrorAt!);
        }

        if (IsAggregateMutationSink(errorAt))
        {
            return true;
        }

        bool crossesControlFlow = IsFlowBreak(errorAt.OpCode) ||
            CollectBranchTargets(method).Contains(errorAt);
        if (!crossesControlFlow)
        {
            return false;
        }

        for (Instruction? current = errorAt.Next; current is not null; current = current.Next)
        {
            if (ReferenceEquals(StoreLocal(method, current), local) ||
                !ReferenceEquals(current, load) && LoadsLocalValue(method, current, local))
            {
                return false;
            }
            if (IsAggregateMutationSink(current))
            {
                return true;
            }
        }
        return false;
    }

    private static bool IsAggregateMutationSink(Instruction instruction)
    {
        if (instruction.OpCode.Code is Code.Stfld or Code.Stobj or Code.Initobj or
            Code.Stind_I or Code.Stind_I1 or Code.Stind_I2 or Code.Stind_I4 or Code.Stind_I8 or
            Code.Stind_R4 or Code.Stind_R8 or Code.Stind_Ref or Code.Stelem_I or Code.Stelem_I1 or
            Code.Stelem_I2 or Code.Stelem_I4 or Code.Stelem_I8 or Code.Stelem_R4 or Code.Stelem_R8 or
            Code.Stelem_Ref or Code.Stelem_Any)
        {
            return true;
        }
        if (instruction.OpCode.Code is not (Code.Call or Code.Callvirt) ||
            instruction.Operand is not MethodReference called ||
            IsKnownNonMutatingAggregateCall(called))
        {
            return false;
        }
        return called.HasThis && CanCarryAggregateMutation(called.DeclaringType);
    }

    private static void RewriteAggregateFieldAccess(
        ModuleDefinition module,
        WeaveApi api,
        IReadOnlyList<MethodDefinition> methods,
        IReadOnlyDictionary<FieldDefinition, WovenAggregateField> plan,
        IReadOnlyList<AggregateMutationRewrite> rewrites)
    {
        var byMethod = rewrites.GroupBy(rewrite => rewrite.Method).ToDictionary(
            group => group.Key,
            group => group.ToList());
        foreach (MethodDefinition method in methods)
        {
            if (byMethod.TryGetValue(method, out List<AggregateMutationRewrite>? methodRewrites))
            {
                foreach (AggregateMutationRewrite rewrite in methodRewrites.OrderByDescending(
                             candidate => candidate.Root.Offset))
                {
                    ApplyAggregateMutationRewrite(module, api, rewrite);
                }
            }

            bool isConstructor = method.IsConstructor && !method.IsStatic;
            ILProcessor il = method.Body.GetILProcessor();
            foreach (Instruction instruction in method.Body.Instructions.ToArray())
            {
                if (instruction.Operand is not FieldReference reference ||
                    reference.Resolve() is not FieldDefinition definition ||
                    !plan.TryGetValue(definition, out WovenAggregateField? woven))
                {
                    continue;
                }
                if (woven.PreserveConstructorScratch &&
                    isConstructor &&
                    method.DeclaringType == woven.Field.DeclaringType)
                {
                    continue;
                }
                if (instruction.OpCode == OpCodes.Ldfld)
                {
                    instruction.OpCode = OpCodes.Call;
                    instruction.Operand = woven.Getter;
                }
                else if (instruction.OpCode == OpCodes.Stfld)
                {
                    if (isConstructor && method.DeclaringType == woven.Field.DeclaringType &&
                        IsThisFieldReceiver(method, instruction))
                    {
                        instruction.OpCode = OpCodes.Pop;
                        instruction.Operand = null;
                        il.InsertAfter(instruction, il.Create(OpCodes.Pop));
                    }
                    else
                    {
                        instruction.OpCode = OpCodes.Call;
                        instruction.Operand = woven.Setter;
                    }
                }
                else if (instruction.OpCode == OpCodes.Ldflda)
                {
                    throw new WeaverException(
                        $"unplanned aggregate managed address remains at '{method.FullName}' " +
                        $"IL_{instruction.Offset:x4} for '{woven.Field.FullName}'.");
                }
            }
        }
    }

    private static void ApplyAggregateMutationRewrite(
        ModuleDefinition module,
        WeaveApi api,
        AggregateMutationRewrite rewrite)
    {
        MethodDefinition method = rewrite.Method;
        ILProcessor il = method.Body.GetILProcessor();
        var reference = (FieldReference)rewrite.Root.Operand;
        var owner = new VariableDefinition(method.Module.ImportReference(reference.DeclaringType));
        var scratch = new VariableDefinition(method.Module.ImportReference(rewrite.Woven.Field.FieldType));
        method.Body.Variables.Add(owner);
        method.Body.Variables.Add(scratch);
        method.Body.InitLocals = true;

        rewrite.Root.OpCode = OpCodes.Stloc;
        rewrite.Root.Operand = owner;
        InsertAfterInOrder(
            il,
            rewrite.Root,
            il.Create(OpCodes.Ldloc, owner),
            il.Create(OpCodes.Call, rewrite.Woven.Getter),
            il.Create(OpCodes.Stloc, scratch),
            il.Create(rewrite.AddressRoot ? OpCodes.Ldloca : OpCodes.Ldloc, scratch));

        if (rewrite.Analysis.WritePaths.Count == 0)
        {
            return;
        }

        if (rewrite.Woven.PreserveConstructorScratch ||
            rewrite.Analysis.WritePaths.Any(path => path.Length == 0))
        {
            InsertAfterInOrder(
                il,
                rewrite.Analysis.Sink!,
                il.Create(OpCodes.Ldloc, owner),
                il.Create(OpCodes.Ldloc, scratch),
                il.Create(OpCodes.Call, rewrite.Woven.Setter));
            return;
        }

        AggregateRootLeaf[] affectedLeaves = rewrite.Woven.Leaves.Where(leaf =>
            rewrite.Analysis.WritePaths.Any(path => AggregatePathCoversLeaf(path, leaf))).ToArray();
        if (affectedLeaves.Length == 0)
        {
            throw new WeaverException(
                $"aggregate mutation in '{method.FullName}' produced no flattened leaf writeback for " +
                $"'{rewrite.Woven.Field.FullName}'.");
        }

        MethodDefinition atomicWriteback = GetOrCreateAggregateAtomicWriteback(
            module, api, rewrite.Woven, affectedLeaves);
        InsertAfterInOrder(
            il,
            rewrite.Analysis.Sink!,
            il.Create(OpCodes.Ldloc, owner),
            il.Create(OpCodes.Ldloc, scratch),
            il.Create(OpCodes.Call, atomicWriteback));
    }

    private static MethodDefinition GetOrCreateAggregateAtomicWriteback(
        ModuleDefinition module,
        WeaveApi api,
        WovenAggregateField woven,
        IReadOnlyList<AggregateRootLeaf> affectedLeaves)
    {
        string key = string.Join(
            "\u001f",
            affectedLeaves.Select(leaf => leaf.StorageName).OrderBy(
                name => name,
                System.StringComparer.Ordinal));
        if (woven.AtomicWritebacks.TryGetValue(key, out MethodDefinition? existing))
        {
            return existing;
        }

        string safeName = SafeGeneratedIdentifier(woven.Field.Name);
        var helper = new MethodDefinition(
            $"<{safeName}>k__AggregateAtomicWriteback{woven.AtomicWritebacks.Count}",
            MethodAttributes.Assembly | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        helper.Parameters.Add(new ParameterDefinition(
            "value",
            ParameterAttributes.None,
            module.ImportReference(woven.Field.FieldType)));
        EmitAggregateRootWriteBody(module, api, helper, woven, affectedLeaves);
        woven.DeclaringType.Methods.Add(helper);
        woven.AtomicWritebacks.Add(key, helper);
        return helper;
    }

    private static bool AggregatePathCoversLeaf(
        IReadOnlyList<FieldReference> path,
        AggregateRootLeaf leaf)
    {
        if (path.Count > leaf.Segments.Count)
        {
            return false;
        }
        for (int index = 0; index < path.Count; index++)
        {
            FieldDefinition? written = path[index].Resolve();
            if (written != leaf.Segments[index].Field)
            {
                return false;
            }
        }
        return true;
    }

    private enum AggregateLeafKind
    {
        Scalar,
        AssetRef,
        NodeRef,
        ComponentRef,
        SerializedReference,
    }

    private sealed record AggregateAccessors(
        MethodDefinition Getter,
        MethodDefinition Setter);

    private sealed record ResolvedAggregateSegment(
        TypeReference OwnerType,
        FieldDefinition Field,
        TypeReference ValueType,
        AggregateAccessors Accessors);

    private sealed record ResolvedAggregateLeaf(
        byte Tag,
        AggregateLeafKind Kind,
        TypeReference CodecType,
        IReadOnlyList<ResolvedAggregateSegment> Segments);

    private sealed record AggregateNode(
        string Key,
        string ParentKey,
        int Depth,
        TypeReference ValueType,
        ResolvedAggregateSegment Segment);

    private sealed class ResolvedAggregateLayout
    {
        public ResolvedAggregateLayout(
            TypeReference rootType,
            IReadOnlyList<ResolvedAggregateLeaf> leaves,
            IReadOnlyList<AggregateNode> nodes)
        {
            RootType = rootType;
            Leaves = leaves;
            Nodes = nodes;
        }

        public TypeReference RootType { get; }
        public IReadOnlyList<ResolvedAggregateLeaf> Leaves { get; }
        public IReadOnlyList<AggregateNode> Nodes { get; }
    }

    private static void CreateAggregateRoleCodecMethods(
        ModuleDefinition module,
        WeaveApi api,
        TypeDefinition owner,
        AggregateRoleCodec codec)
    {
        if (codec.Encode is not null && codec.Decode is not null)
        {
            return;
        }

        ResolvedAggregateLayout layout = ResolveAggregateLayout(module, codec);
        string safeRoleName = SafeGeneratedIdentifier(codec.RoleName);

        if (codec.ContainsSerializedReferences)
        {
            TypeDefinition writerDefinition = WeaveApi.ResolveEngineType(
                module,
                "Acacia.Engine.AcaciaReferenceValueWriter",
                out bool writerLocal);
            TypeReference writerType = writerLocal
                ? writerDefinition
                : module.ImportReference(writerDefinition);
            TypeDefinition resolverDefinition = WeaveApi.ResolveEngineType(
                module,
                "Acacia.Engine.AcaciaReferenceValueResolver",
                out bool resolverLocal);
            TypeReference resolverType = resolverLocal
                ? resolverDefinition
                : module.ImportReference(resolverDefinition);

            var referenceEncode = new MethodDefinition(
                $"<{safeRoleName}>k__AggregateReferenceEncode",
                MethodAttributes.Private | MethodAttributes.Static | MethodAttributes.HideBySig,
                module.TypeSystem.Void);
            referenceEncode.Parameters.Add(new ParameterDefinition(
                "writer", ParameterAttributes.None, writerType));
            referenceEncode.Parameters.Add(new ParameterDefinition(
                "value", ParameterAttributes.None, codec.ValueType));
            EmitAggregateReferenceEncodeBody(module, api, referenceEncode, layout);
            owner.Methods.Add(referenceEncode);
            codec.Encode = referenceEncode;

            var referenceDecode = new MethodDefinition(
                $"<{safeRoleName}>k__AggregateReferenceDecode",
                MethodAttributes.Private | MethodAttributes.Static | MethodAttributes.HideBySig,
                codec.ValueType);
            referenceDecode.Parameters.Add(new ParameterDefinition(
                "payload", ParameterAttributes.None, new ArrayType(module.TypeSystem.Byte)));
            referenceDecode.Parameters.Add(new ParameterDefinition(
                "resolver", ParameterAttributes.None, resolverType));
            EmitAggregateReferenceDecodeBody(module, api, referenceDecode, layout);
            owner.Methods.Add(referenceDecode);
            codec.Decode = referenceDecode;
            return;
        }

        var encode = new MethodDefinition(
            $"<{safeRoleName}>k__AggregateEncode",
            MethodAttributes.Private | MethodAttributes.Static | MethodAttributes.HideBySig,
            new ArrayType(module.TypeSystem.Byte));
        encode.Parameters.Add(new ParameterDefinition(
            "value", ParameterAttributes.None, codec.ValueType));
        EmitAggregateEncodeBody(module, api, encode, layout);
        owner.Methods.Add(encode);
        codec.Encode = encode;

        var decode = new MethodDefinition(
            $"<{safeRoleName}>k__AggregateDecode",
            MethodAttributes.Private | MethodAttributes.Static | MethodAttributes.HideBySig,
            codec.ValueType);
        decode.Parameters.Add(new ParameterDefinition(
            "payload", ParameterAttributes.None, new ArrayType(module.TypeSystem.Byte)));
        EmitAggregateDecodeBody(module, api, decode, layout);
        owner.Methods.Add(decode);
        codec.Decode = decode;
    }

    private static void EmitAggregateReferenceEncodeBody(
        ModuleDefinition module,
        WeaveApi api,
        MethodDefinition method,
        ResolvedAggregateLayout layout)
    {
        method.Body.InitLocals = true;
        TypeReference writerType = module.ImportReference(api.AggregateFieldWriterDef);
        var writer = new VariableDefinition(writerType);
        var root = new VariableDefinition(layout.RootType);
        method.Body.Variables.Add(writer);
        method.Body.Variables.Add(root);

        var nodeLocals = new Dictionary<string, VariableDefinition>(System.StringComparer.Ordinal);
        foreach (AggregateNode node in layout.Nodes)
        {
            var local = new VariableDefinition(node.ValueType);
            method.Body.Variables.Add(local);
            nodeLocals.Add(node.Key, local);
        }

        ILProcessor il = method.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Call, api.BeginAggregateReferenceWrite);
        il.Emit(OpCodes.Stloc, writer);
        il.Emit(OpCodes.Ldarg_1);
        il.Emit(OpCodes.Stloc, root);

        foreach (AggregateNode node in layout.Nodes)
        {
            VariableDefinition parent = node.ParentKey.Length == 0
                ? root
                : nodeLocals[node.ParentKey];
            EmitLoadAggregateField(module, il, parent, node.Segment);
            il.Emit(OpCodes.Stloc, nodeLocals[node.Key]);
            if (!IsValueType(node.ValueType))
                EmitNormalizeAggregateClass(module, il, nodeLocals[node.Key], node.ValueType);
        }

        foreach (ResolvedAggregateLeaf leaf in layout.Leaves)
        {
            il.Emit(OpCodes.Ldloc, writer);
            if (leaf.Kind == AggregateLeafKind.Scalar)
                il.Emit(OpCodes.Ldc_I4, (int)leaf.Tag);
            ResolvedAggregateSegment terminal = leaf.Segments[^1];
            string parentKey = leaf.Segments.Count == 1
                ? string.Empty
                : string.Join("\u001f", leaf.Segments.Take(leaf.Segments.Count - 1)
                    .Select(segment => segment.Field.Name));
            VariableDefinition parent = parentKey.Length == 0 ? root : nodeLocals[parentKey];
            EmitLoadAggregateField(module, il, parent, terminal);

            MethodReference write = leaf.Kind switch
            {
                AggregateLeafKind.AssetRef => api.AggregateWriterWriteAssetRef,
                AggregateLeafKind.NodeRef => api.AggregateWriterWriteNode,
                AggregateLeafKind.ComponentRef => api.AggregateWriterWriteComponent,
                AggregateLeafKind.SerializedReference =>
                    api.AggregateWriterWriteSerializedReference,
                _ => api.AggregateWriterWrite,
            };
            il.Emit(OpCodes.Call, GenericMethodOver(write, leaf.CodecType));
        }

        il.Emit(OpCodes.Ldloc, writer);
        il.Emit(OpCodes.Callvirt, api.AggregateWriterFinishReference);
        il.Emit(OpCodes.Ret);
    }

    private static void EmitAggregateReferenceDecodeBody(
        ModuleDefinition module,
        WeaveApi api,
        MethodDefinition method,
        ResolvedAggregateLayout layout)
    {
        method.Body.InitLocals = true;
        TypeReference readerType = module.ImportReference(api.AggregateFieldReaderDef);
        var reader = new VariableDefinition(readerType);
        var root = new VariableDefinition(layout.RootType);
        method.Body.Variables.Add(reader);
        method.Body.Variables.Add(root);
        var nodeLocals = new Dictionary<string, VariableDefinition>(System.StringComparer.Ordinal);
        foreach (AggregateNode node in layout.Nodes)
        {
            var local = new VariableDefinition(node.ValueType);
            method.Body.Variables.Add(local);
            nodeLocals.Add(node.Key, local);
        }

        ILProcessor il = method.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldarg_1);
        il.Emit(OpCodes.Call, api.BeginAggregateReferenceRead);
        il.Emit(OpCodes.Stloc, reader);
        EmitInitializeAggregateLocal(module, il, root, layout.RootType);
        foreach (AggregateNode node in layout.Nodes)
            EmitInitializeAggregateLocal(module, il, nodeLocals[node.Key], node.ValueType);

        foreach (ResolvedAggregateLeaf leaf in layout.Leaves)
        {
            ResolvedAggregateSegment terminal = leaf.Segments[^1];
            string parentKey = leaf.Segments.Count == 1
                ? string.Empty
                : string.Join("\u001f", leaf.Segments.Take(leaf.Segments.Count - 1)
                    .Select(segment => segment.Field.Name));
            VariableDefinition parent = parentKey.Length == 0 ? root : nodeLocals[parentKey];
            EmitLoadAggregateReceiver(il, parent, terminal.OwnerType);
            il.Emit(OpCodes.Ldloc, reader);
            if (leaf.Kind == AggregateLeafKind.Scalar)
                il.Emit(OpCodes.Ldc_I4, (int)leaf.Tag);
            if (leaf.Kind == AggregateLeafKind.SerializedReference)
            {
                il.Emit(OpCodes.Ldstr, string.Join(
                    ".",
                    leaf.Segments.Select(segment => segment.Field.Name)));
            }
            MethodReference read = leaf.Kind switch
            {
                AggregateLeafKind.AssetRef => api.AggregateReaderReadAssetRef,
                AggregateLeafKind.NodeRef => api.AggregateReaderReadNode,
                AggregateLeafKind.ComponentRef => api.AggregateReaderReadComponent,
                AggregateLeafKind.SerializedReference =>
                    api.AggregateReaderReadSerializedReference,
                _ => api.AggregateReaderRead,
            };
            il.Emit(OpCodes.Call, GenericMethodOver(read, leaf.CodecType));
            il.Emit(OpCodes.Call, CloseAggregateAccessor(
                module,
                terminal.Accessors.Setter,
                terminal.OwnerType));
        }

        foreach (AggregateNode node in layout.Nodes.OrderByDescending(candidate => candidate.Depth))
        {
            VariableDefinition parent = node.ParentKey.Length == 0
                ? root
                : nodeLocals[node.ParentKey];
            EmitLoadAggregateReceiver(il, parent, node.Segment.OwnerType);
            il.Emit(OpCodes.Ldloc, nodeLocals[node.Key]);
            il.Emit(OpCodes.Call, CloseAggregateAccessor(
                module,
                node.Segment.Accessors.Setter,
                node.Segment.OwnerType));
        }

        il.Emit(OpCodes.Ldloc, reader);
        il.Emit(OpCodes.Callvirt, api.AggregateReaderFinish);
        il.Emit(OpCodes.Ldloc, root);
        il.Emit(OpCodes.Ret);
    }

    private static string SafeGeneratedIdentifier(string value)
    {
        var chars = value.Select(character =>
            char.IsLetterOrDigit(character) || character == '_' ? character : '_').ToArray();
        return new string(chars);
    }

    private static ResolvedAggregateLayout ResolveAggregateLayout(
        ModuleDefinition module,
        AggregateRoleCodec codec)
    {
        var leaves = new List<ResolvedAggregateLeaf>();
        var nodes = new Dictionary<string, AggregateNode>(System.StringComparer.Ordinal);
        var seenLeafPaths = new HashSet<string>(System.StringComparer.Ordinal);

        foreach (ManifestLayoutLeaf manifestLeaf in codec.Layout)
        {
            if (manifestLeaf.Path.Count == 0)
            {
                throw new WeaverException(
                    $"aggregate role '{codec.RoleName}' contains an empty layout path.");
            }

            string leafKey = string.Join("\u001f", manifestLeaf.Path);
            if (!seenLeafPaths.Add(leafKey))
            {
                throw new WeaverException(
                    $"aggregate role '{codec.RoleName}' repeats layout path " +
                    $"'{string.Join(".", manifestLeaf.Path)}'.");
            }

            TypeReference currentType = codec.ValueType;
            var segments = new List<ResolvedAggregateSegment>();
            for (int index = 0; index < manifestLeaf.Path.Count; index++)
            {
                string memberName = manifestLeaf.Path[index];
                (FieldDefinition Field, TypeReference OwnerType)? resolvedField =
                    ResolveAggregateField(module, currentType, memberName);
                if (resolvedField is null)
                {
                    throw new WeaverException(
                        $"aggregate role '{codec.RoleName}' layout path " +
                        $"'{string.Join(".", manifestLeaf.Path)}' names missing instance field " +
                        $"'{memberName}' on compiled type '{currentType.FullName}' or its same-assembly " +
                        "serializable base chain.");
                }
                FieldDefinition field = resolvedField.Value.Field;
                TypeReference ownerType = resolvedField.Value.OwnerType;
                TypeDefinition definition = field.DeclaringType;
                if (field.IsInitOnly)
                {
                    throw new WeaverException(
                        $"aggregate role '{codec.RoleName}' layout path " +
                        $"'{string.Join(".", manifestLeaf.Path)}' reaches readonly field " +
                        $"'{field.FullName}', which cannot be reconstructed by value.");
                }
                if (field.DeclaringType.Module != module)
                {
                    throw new WeaverException(
                        $"aggregate role '{codec.RoleName}' reaches field '{field.FullName}' in another " +
                        "assembly; private aggregate access helpers can only be injected into the assembly " +
                        "being woven.");
                }

                TypeReference valueType = CloseAggregateFieldType(
                    module, field.FieldType, definition, ownerType);
                AggregateAccessors accessors = EnsureAggregateAccessors(module, field);
                var segment = new ResolvedAggregateSegment(
                    module.ImportReference(ownerType), field, valueType, accessors);
                segments.Add(segment);

                if (index + 1 < manifestLeaf.Path.Count)
                {
                    string key = string.Join("\u001f", manifestLeaf.Path.Take(index + 1));
                    string parentKey = index == 0
                        ? string.Empty
                        : string.Join("\u001f", manifestLeaf.Path.Take(index));
                    if (!nodes.TryGetValue(key, out AggregateNode? existing))
                    {
                        TypeDefinition childDefinition = SafeResolve(valueType)
                            ?? throw new WeaverException(
                                $"aggregate role '{codec.RoleName}' cannot resolve nested type " +
                                $"'{valueType.FullName}'.");
                        if (!childDefinition.IsValueType &&
                            (childDefinition.IsAbstract || childDefinition.IsInterface))
                        {
                            throw new WeaverException(
                                $"aggregate role '{codec.RoleName}' has abstract/interface nested aggregate " +
                                $"'{valueType.FullName}' at '{string.Join(".", manifestLeaf.Path.Take(index + 1))}'.");
                        }
                        if (childDefinition.IsEnum || !childDefinition.IsSerializable)
                        {
                            throw new WeaverException(
                                $"aggregate role '{codec.RoleName}' has non-[Serializable] intermediate " +
                                $"aggregate '{valueType.FullName}' at " +
                                $"'{string.Join(".", manifestLeaf.Path.Take(index + 1))}'.");
                        }
                        nodes.Add(key, new AggregateNode(
                            key, parentKey, index + 1, valueType, segment));
                    }
                    else if (existing.ValueType.FullName != valueType.FullName)
                    {
                        throw new WeaverException(
                            $"aggregate role '{codec.RoleName}' resolves nested path " +
                            $"'{string.Join(".", manifestLeaf.Path.Take(index + 1))}' to inconsistent types.");
                    }
                }

                currentType = valueType;
            }

            (AggregateLeafKind kind, TypeReference codecType) =
                ClassifyAggregateLayoutLeaf(
                    manifestLeaf.Tag,
                    currentType,
                    codec.RoleName,
                    manifestLeaf.Path,
                    manifestLeaf.ReferenceContract);
            leaves.Add(new ResolvedAggregateLeaf(
                manifestLeaf.Tag, kind, module.ImportReference(codecType), segments));
        }

        return new ResolvedAggregateLayout(
            codec.ValueType,
            leaves,
            nodes.Values.OrderBy(node => node.Depth).ThenBy(node => node.Key).ToList());
    }

    private static (AggregateLeafKind Kind, TypeReference CodecType) ClassifyAggregateLayoutLeaf(
        byte tag,
        TypeReference type,
        string roleName,
        IReadOnlyList<string> path,
        ManifestReferenceContract? referenceContract)
    {
        if (tag <= MaxDynamicScalarTag)
        {
            byte? compiledTag = ScalarTagForType(type);
            if (compiledTag != tag)
            {
                throw new WeaverException(
                    $"aggregate role '{roleName}' layout leaf '{string.Join(".", path)}' carries tag " +
                    $"{tag}, but compiled type '{type.FullName}' maps to " +
                    $"{(compiledTag is null ? "no supported scalar tag" : $"tag {compiledTag.Value}")}.");
            }
            return (AggregateLeafKind.Scalar, type);
        }

        if (tag == AssetRefTypeTag && type is GenericInstanceType assetRef &&
            IsExactEngineType(assetRef.ElementType, AssetRefOpenTypeName) &&
            assetRef.GenericArguments.Count == 1)
        {
            return (AggregateLeafKind.AssetRef, assetRef.GenericArguments[0]);
        }

        if (tag == WorldRefTypeTag && InheritsFrom(type, NodeFullName))
        {
            return (AggregateLeafKind.NodeRef, type);
        }
        if (tag == WorldRefTypeTag && InheritsFrom(type, ComponentFullName))
        {
            return (AggregateLeafKind.ComponentRef, type);
        }
        if (tag == SerializedReferenceRidTypeTag)
        {
            ValidateCompiledReferenceContract(
                type,
                referenceContract,
                $"aggregate role '{roleName}' layout leaf '{string.Join(".", path)}'");
            return (AggregateLeafKind.SerializedReference, type);
        }

        throw new WeaverException(
            $"aggregate role '{roleName}' layout leaf '{string.Join(".", path)}' carries tag {tag}, " +
            $"which does not match compiled type '{type.FullName}'.");
    }

    private static void ValidateAggregateReferenceLayoutContracts(
        ModuleDefinition module,
        TypeReference rootType,
        IReadOnlyList<ManifestLayoutLeaf> layout,
        string site)
    {
        foreach (ManifestLayoutLeaf leaf in layout.Where(candidate =>
                     candidate.Tag == SerializedReferenceRidTypeTag))
        {
            TypeReference currentType = module.ImportReference(rootType);
            foreach (string memberName in leaf.Path)
            {
                (FieldDefinition Field, TypeReference OwnerType)? resolved =
                    ResolveAggregateField(module, currentType, memberName);
                if (resolved is null)
                {
                    throw new WeaverException(
                        $"{site} RID layout path '{string.Join(".", leaf.Path)}' names missing " +
                        $"serialized field '{memberName}' on compiled type '{currentType.FullName}'.");
                }
                currentType = CloseAggregateFieldType(
                    module,
                    resolved.Value.Field.FieldType,
                    resolved.Value.Field.DeclaringType,
                    resolved.Value.OwnerType);
            }
            ValidateCompiledReferenceContract(
                currentType,
                leaf.ReferenceContract,
                $"{site} layout leaf '{string.Join(".", leaf.Path)}'");
        }
    }

    private static AggregateAccessors EnsureAggregateAccessors(
        ModuleDefinition module,
        FieldDefinition field)
    {
        string safeName = SafeGeneratedIdentifier(field.Name);
        string getterName = $"<{safeName}>k__AcaciaAggregateGet";
        string setterName = $"<{safeName}>k__AcaciaAggregateSet";
        MethodDefinition? existingGetter = field.DeclaringType.Methods.FirstOrDefault(
            method => method.Name == getterName && !method.IsStatic && method.Parameters.Count == 0);
        MethodDefinition? existingSetter = field.DeclaringType.Methods.FirstOrDefault(
            method => method.Name == setterName && !method.IsStatic && method.Parameters.Count == 1);
        if (existingGetter is not null && existingSetter is not null)
        {
            return new AggregateAccessors(existingGetter, existingSetter);
        }

        var getter = new MethodDefinition(
            getterName,
            MethodAttributes.Assembly | MethodAttributes.HideBySig,
            field.FieldType);
        FieldReference fieldReference = AggregateFieldReference(module, field);
        ILProcessor getterIl = getter.Body.GetILProcessor();
        getterIl.Emit(OpCodes.Ldarg_0);
        getterIl.Emit(OpCodes.Ldfld, fieldReference);
        getterIl.Emit(OpCodes.Ret);
        field.DeclaringType.Methods.Add(getter);

        var setter = new MethodDefinition(
            setterName,
            MethodAttributes.Assembly | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        setter.Parameters.Add(new ParameterDefinition(
            "value", ParameterAttributes.None, field.FieldType));
        ILProcessor setterIl = setter.Body.GetILProcessor();
        setterIl.Emit(OpCodes.Ldarg_0);
        setterIl.Emit(OpCodes.Ldarg_1);
        setterIl.Emit(OpCodes.Stfld, fieldReference);
        setterIl.Emit(OpCodes.Ret);
        field.DeclaringType.Methods.Add(setter);
        return new AggregateAccessors(getter, setter);
    }

    private static FieldReference AggregateFieldReference(
        ModuleDefinition module,
        FieldDefinition field)
    {
        if (!field.DeclaringType.HasGenericParameters)
        {
            return field;
        }

        var owner = new GenericInstanceType(module.ImportReference(field.DeclaringType));
        foreach (GenericParameter parameter in field.DeclaringType.GenericParameters)
        {
            owner.GenericArguments.Add(parameter);
        }
        return new FieldReference(field.Name, field.FieldType, owner);
    }

    private static TypeReference CloseAggregateFieldType(
        ModuleDefinition module,
        TypeReference fieldType,
        TypeDefinition ownerDefinition,
        TypeReference closedOwner)
    {
        if (fieldType is GenericParameter parameter &&
            parameter.Type == GenericParameterType.Type &&
            parameter.Owner is TypeReference parameterOwner &&
            (ReferenceEquals(parameterOwner, ownerDefinition) ||
             parameterOwner.FullName == ownerDefinition.FullName) &&
            closedOwner is GenericInstanceType closed &&
            parameter.Position < closed.GenericArguments.Count)
        {
            return module.ImportReference(closed.GenericArguments[parameter.Position]);
        }

        if (fieldType is ArrayType array)
        {
            return new ArrayType(
                CloseAggregateFieldType(module, array.ElementType, ownerDefinition, closedOwner),
                array.Rank);
        }
        if (fieldType is GenericInstanceType generic)
        {
            var result = new GenericInstanceType(module.ImportReference(generic.ElementType));
            foreach (TypeReference argument in generic.GenericArguments)
            {
                result.GenericArguments.Add(
                    CloseAggregateFieldType(module, argument, ownerDefinition, closedOwner));
            }
            return result;
        }
        return module.ImportReference(fieldType);
    }

    private static MethodReference CloseAggregateAccessor(
        ModuleDefinition module,
        MethodDefinition method,
        TypeReference ownerType)
    {
        MethodReference imported = module.ImportReference(method);
        if (ownerType is not GenericInstanceType)
        {
            return imported;
        }

        var reference = new MethodReference(
            imported.Name,
            imported.ReturnType,
            module.ImportReference(ownerType))
        {
            HasThis = true,
            ExplicitThis = imported.ExplicitThis,
            CallingConvention = imported.CallingConvention,
        };
        foreach (ParameterDefinition parameter in imported.Parameters)
        {
            reference.Parameters.Add(new ParameterDefinition(parameter.ParameterType));
        }
        return reference;
    }

    private static void EmitAggregateEncodeBody(
        ModuleDefinition module,
        WeaveApi api,
        MethodDefinition method,
        ResolvedAggregateLayout layout)
    {
        method.Body.InitLocals = true;
        TypeReference writerType = module.ImportReference(api.AggregateFieldWriterDef);
        var writer = new VariableDefinition(writerType);
        var root = new VariableDefinition(layout.RootType);
        method.Body.Variables.Add(writer);
        method.Body.Variables.Add(root);

        var nodeLocals = new Dictionary<string, VariableDefinition>(System.StringComparer.Ordinal);
        foreach (AggregateNode node in layout.Nodes)
        {
            var local = new VariableDefinition(node.ValueType);
            method.Body.Variables.Add(local);
            nodeLocals.Add(node.Key, local);
        }

        ILProcessor il = method.Body.GetILProcessor();
        il.Emit(OpCodes.Call, api.BeginAggregateWrite);
        il.Emit(OpCodes.Stloc, writer);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Stloc, root);

        foreach (AggregateNode node in layout.Nodes)
        {
            VariableDefinition parent = node.ParentKey.Length == 0
                ? root
                : nodeLocals[node.ParentKey];
            EmitLoadAggregateField(module, il, parent, node.Segment);
            il.Emit(OpCodes.Stloc, nodeLocals[node.Key]);
            if (!IsValueType(node.ValueType))
            {
                EmitNormalizeAggregateClass(module, il, nodeLocals[node.Key], node.ValueType);
            }
        }

        foreach (ResolvedAggregateLeaf leaf in layout.Leaves)
        {
            il.Emit(OpCodes.Ldloc, writer);
            if (leaf.Kind == AggregateLeafKind.Scalar)
            {
                il.Emit(OpCodes.Ldc_I4, (int)leaf.Tag);
            }
            ResolvedAggregateSegment terminal = leaf.Segments[^1];
            string parentKey = leaf.Segments.Count == 1
                ? string.Empty
                : string.Join("\u001f", leaf.Segments.Take(leaf.Segments.Count - 1)
                    .Select(segment => segment.Field.Name));
            VariableDefinition parent = parentKey.Length == 0 ? root : nodeLocals[parentKey];
            EmitLoadAggregateField(module, il, parent, terminal);

            MethodReference write = leaf.Kind switch
            {
                AggregateLeafKind.AssetRef => api.AggregateWriterWriteAssetRef,
                AggregateLeafKind.NodeRef => api.AggregateWriterWriteNode,
                AggregateLeafKind.ComponentRef => api.AggregateWriterWriteComponent,
                _ => api.AggregateWriterWrite,
            };
            il.Emit(OpCodes.Call, GenericMethodOver(write, leaf.CodecType));
        }

        il.Emit(OpCodes.Ldloc, writer);
        il.Emit(OpCodes.Callvirt, api.AggregateWriterFinish);
        il.Emit(OpCodes.Ret);
    }

    private static void EmitAggregateDecodeBody(
        ModuleDefinition module,
        WeaveApi api,
        MethodDefinition method,
        ResolvedAggregateLayout layout)
    {
        method.Body.InitLocals = true;
        TypeReference readerType = module.ImportReference(api.AggregateFieldReaderDef);
        var reader = new VariableDefinition(readerType);
        var root = new VariableDefinition(layout.RootType);
        method.Body.Variables.Add(reader);
        method.Body.Variables.Add(root);
        var nodeLocals = new Dictionary<string, VariableDefinition>(System.StringComparer.Ordinal);
        foreach (AggregateNode node in layout.Nodes)
        {
            var local = new VariableDefinition(node.ValueType);
            method.Body.Variables.Add(local);
            nodeLocals.Add(node.Key, local);
        }

        ILProcessor il = method.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Call, api.BeginAggregateRead);
        il.Emit(OpCodes.Stloc, reader);
        EmitInitializeAggregateLocal(module, il, root, layout.RootType);
        foreach (AggregateNode node in layout.Nodes)
        {
            VariableDefinition local = nodeLocals[node.Key];
            EmitInitializeAggregateLocal(module, il, local, node.ValueType);
        }

        foreach (ResolvedAggregateLeaf leaf in layout.Leaves)
        {
            ResolvedAggregateSegment terminal = leaf.Segments[^1];
            string parentKey = leaf.Segments.Count == 1
                ? string.Empty
                : string.Join("\u001f", leaf.Segments.Take(leaf.Segments.Count - 1)
                    .Select(segment => segment.Field.Name));
            VariableDefinition parent = parentKey.Length == 0 ? root : nodeLocals[parentKey];
            EmitLoadAggregateReceiver(il, parent, terminal.OwnerType);
            il.Emit(OpCodes.Ldloc, reader);
            if (leaf.Kind == AggregateLeafKind.Scalar)
            {
                il.Emit(OpCodes.Ldc_I4, (int)leaf.Tag);
            }
            MethodReference read = leaf.Kind switch
            {
                AggregateLeafKind.AssetRef => api.AggregateReaderReadAssetRef,
                AggregateLeafKind.NodeRef => api.AggregateReaderReadNode,
                AggregateLeafKind.ComponentRef => api.AggregateReaderReadComponent,
                _ => api.AggregateReaderRead,
            };
            il.Emit(OpCodes.Call, GenericMethodOver(read, leaf.CodecType));
            il.Emit(OpCodes.Call, CloseAggregateAccessor(module, terminal.Accessors.Setter, terminal.OwnerType));
        }

        foreach (AggregateNode node in layout.Nodes.OrderByDescending(candidate => candidate.Depth))
        {
            VariableDefinition parent = node.ParentKey.Length == 0
                ? root
                : nodeLocals[node.ParentKey];
            EmitLoadAggregateReceiver(il, parent, node.Segment.OwnerType);
            il.Emit(OpCodes.Ldloc, nodeLocals[node.Key]);
            il.Emit(OpCodes.Call, CloseAggregateAccessor(
                module, node.Segment.Accessors.Setter, node.Segment.OwnerType));
        }

        il.Emit(OpCodes.Ldloc, reader);
        il.Emit(OpCodes.Callvirt, api.AggregateReaderFinish);
        il.Emit(OpCodes.Ldloc, root);
        il.Emit(OpCodes.Ret);
    }

    private static void EmitLoadAggregateField(
        ModuleDefinition module,
        ILProcessor il,
        VariableDefinition owner,
        ResolvedAggregateSegment segment)
    {
        EmitLoadAggregateReceiver(il, owner, segment.OwnerType);
        il.Emit(OpCodes.Call, CloseAggregateAccessor(
            module, segment.Accessors.Getter, segment.OwnerType));
    }

    private static void EmitLoadAggregateReceiver(
        ILProcessor il,
        VariableDefinition owner,
        TypeReference ownerType)
    {
        il.Emit(IsValueType(ownerType) ? OpCodes.Ldloca : OpCodes.Ldloc, owner);
    }

    private static void EmitNormalizeAggregateClass(
        ModuleDefinition module,
        ILProcessor il,
        VariableDefinition local,
        TypeReference type)
    {
        var ready = Instruction.Create(OpCodes.Nop);
        il.Emit(OpCodes.Ldloc, local);
        il.Emit(OpCodes.Brtrue, ready);
        EmitCreateAggregateClass(module, il, type);
        il.Emit(OpCodes.Stloc, local);
        il.Append(ready);
    }

    private static void EmitCreateAggregateClass(
        ModuleDefinition module,
        ILProcessor il,
        TypeReference type)
    {
        TypeDefinition definition = SafeResolve(type)
            ?? throw new WeaverException(
                $"cannot resolve aggregate class '{type.FullName}' for default construction.");
        MethodDefinition factory = EnsureAggregateFactory(module, definition);
        il.Emit(OpCodes.Call, CloseAggregateFactory(module, factory, type));
    }

    private static MethodDefinition EnsureAggregateFactory(
        ModuleDefinition module,
        TypeDefinition type)
    {
        const string factoryName = "<Acacia>k__AggregateCreate";
        MethodDefinition? existing = type.Methods.FirstOrDefault(method =>
            method.Name == factoryName && method.IsStatic && method.Parameters.Count == 0);
        if (existing is not null)
        {
            return existing;
        }

        MethodDefinition constructor = type.Methods.FirstOrDefault(method =>
            method.IsConstructor && !method.IsStatic && method.Parameters.Count == 0)
            ?? throw new WeaverException(
                $"serializable aggregate class '{type.FullName}' must declare a parameterless " +
                "constructor so null/default values can run its field initializers.");
        var factory = new MethodDefinition(
            factoryName,
            MethodAttributes.Assembly | MethodAttributes.Static | MethodAttributes.HideBySig,
            module.ImportReference(type));
        ILProcessor il = factory.Body.GetILProcessor();
        il.Emit(OpCodes.Newobj, constructor);
        il.Emit(OpCodes.Ret);
        type.Methods.Add(factory);
        return factory;
    }

    private static MethodReference CloseAggregateFactory(
        ModuleDefinition module,
        MethodDefinition factory,
        TypeReference closedType)
    {
        MethodReference imported = module.ImportReference(factory);
        if (closedType is not GenericInstanceType)
        {
            return imported;
        }
        return new MethodReference(
            imported.Name,
            imported.ReturnType,
            module.ImportReference(closedType))
        {
            HasThis = false,
            CallingConvention = imported.CallingConvention,
        };
    }

    private static GenericInstanceType AggregateFuncType(
        ModuleDefinition module,
        TypeReference argument,
        TypeReference result)
    {
        var funcOpen = new TypeReference(
            "System", "Func`2", module, module.TypeSystem.CoreLibrary);
        var first = new GenericParameter(funcOpen);
        var second = new GenericParameter(funcOpen);
        funcOpen.GenericParameters.Add(first);
        funcOpen.GenericParameters.Add(second);
        var closed = new GenericInstanceType(funcOpen);
        closed.GenericArguments.Add(argument);
        closed.GenericArguments.Add(result);
        return closed;
    }

    private static void EmitAggregateCodecDelegate(
        ModuleDefinition module,
        ILProcessor il,
        MethodDefinition method,
        TypeReference argument,
        TypeReference result)
    {
        GenericInstanceType funcType = AggregateFuncType(module, argument, result);
        var ctor = new MethodReference(".ctor", module.TypeSystem.Void, funcType)
        {
            HasThis = true,
        };
        ctor.Parameters.Add(new ParameterDefinition(module.TypeSystem.Object));
        ctor.Parameters.Add(new ParameterDefinition(module.TypeSystem.IntPtr));
        il.Emit(OpCodes.Ldnull);
        il.Emit(OpCodes.Ldftn, method);
        il.Emit(OpCodes.Newobj, ctor);
    }

    private static void EmitReferenceAggregateCodecDelegates(
        ModuleDefinition module,
        ILProcessor il,
        AggregateRoleCodec codec,
        TypeReference valueType)
    {
        if (!codec.ContainsSerializedReferences)
        {
            throw new WeaverException(
                $"aggregate role '{codec.RoleName}' does not contain serialized references.");
        }
        EmitEngineGenericDelegate(
            module,
            il,
            "Acacia.Engine.AcaciaReferenceValueEncoder`1",
            valueType,
            codec.Encode);
        EmitEngineGenericDelegate(
            module,
            il,
            "Acacia.Engine.AcaciaReferenceAggregateDecoder`1",
            valueType,
            codec.Decode);
    }

    private static void EmitEngineGenericDelegate(
        ModuleDefinition module,
        ILProcessor il,
        string delegateFullName,
        TypeReference valueType,
        MethodDefinition method)
    {
        TypeDefinition delegateDefinition = WeaveApi.ResolveEngineType(
            module,
            delegateFullName,
            out bool delegateLocal);
        TypeReference delegateOpen = delegateLocal
            ? delegateDefinition
            : module.ImportReference(delegateDefinition);
        var delegateType = new GenericInstanceType(delegateOpen);
        delegateType.GenericArguments.Add(valueType);
        var constructor = new MethodReference(
            ".ctor",
            module.TypeSystem.Void,
            delegateType)
        {
            HasThis = true,
        };
        constructor.Parameters.Add(new ParameterDefinition(module.TypeSystem.Object));
        constructor.Parameters.Add(new ParameterDefinition(module.TypeSystem.IntPtr));
        il.Emit(OpCodes.Ldnull);
        il.Emit(OpCodes.Ldftn, method);
        il.Emit(OpCodes.Newobj, constructor);
    }

    private static void EmitOptionalAggregateCodecDelegates(
        ModuleDefinition module,
        ILProcessor il,
        AggregateRoleCodec? codec,
        TypeReference valueType)
    {
        if (codec is null)
        {
            il.Emit(OpCodes.Ldnull);
            il.Emit(OpCodes.Ldnull);
            return;
        }

        if (codec.ContainsSerializedReferences)
        {
            throw new WeaverException(
                $"RID-bearing aggregate role '{codec.RoleName}' requires graph-aware codec delegates.");
        }

        EmitAggregateCodecDelegate(
            module,
            il,
            codec.Encode,
            valueType,
            new ArrayType(module.TypeSystem.Byte));
        EmitAggregateCodecDelegate(
            module,
            il,
            codec.Decode,
            new ArrayType(module.TypeSystem.Byte),
            valueType);
    }
}
