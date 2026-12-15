using Acacia.Shared;
using Acacia.Weaver.ShippedMetadata;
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
            CanonicalAggregateField manifest,
            IReadOnlyList<AggregateRootLeaf> leaves,
            IReadOnlyList<AggregateNode> nodes
        )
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
        public CanonicalAggregateField Manifest { get; }
        public IReadOnlyList<AggregateRootLeaf> Leaves { get; }
        public IReadOnlyList<AggregateNode> Nodes { get; }
        public MethodDefinition Getter { get; set; } = null!;
        public MethodDefinition Setter { get; set; } = null!;
        public MethodDefinition ReferenceCaptureHelper { get; set; } = null!;
        public bool PreserveConstructorScratch { get; set; }
        public Dictionary<string, MethodDefinition> AtomicWritebacks { get; } = new(System.StringComparer.Ordinal);
    }

    private sealed class AggregateRootLeaf
    {
        public AggregateRootLeaf(
            string storageName,
            IReadOnlyList<ResolvedAggregateSegment> segments,
            CanonicalFixedField? fixedField,
            int fixedOffset,
            CanonicalDynamicField? dynamicField
        )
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
        public CanonicalFixedField? FixedField { get; }
        public int FixedOffset { get; }
        public CanonicalDynamicField? DynamicField { get; }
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
        bool AddressRoot
    );

    private static Dictionary<FieldDefinition, WovenAggregateField> BuildAggregatePlan(
        ModuleDefinition module,
        IReadOnlyList<CanonicalTypeMetadata> manifestTypes
    )
    {
        var plan = new Dictionary<FieldDefinition, WovenAggregateField>();

        foreach (CanonicalTypeMetadata manifestType in manifestTypes)
        {
            TypeDefinition scriptType;
            try
            {
                scriptType = ResolveLocalManifestTypeDefinition(module, manifestType);
            }
            catch (WeaverException)
            {
                continue;
            }

            var fixedOffsets = new Dictionary<CanonicalFixedField, int>();
            for (int index = 0; index < manifestType.Layout.Fields.Count; index++)
            {
                CanonicalFieldLayout layoutField = manifestType.Layout.Fields[index];
                fixedOffsets.Add(layoutField.Field, layoutField.Offset);
            }

            var aggregateByPath = new Dictionary<string, CanonicalAggregateField>(System.StringComparer.Ordinal);
            foreach (CanonicalAggregateField aggregate in manifestType.AggregateFields)
            {
                string key = string.Join("\u001f", aggregate.MemberPath);
                if (!aggregateByPath.TryAdd(key, aggregate))
                {
                    throw new WeaverException(
                        $"ECS aggregate metadata for '{manifestType.FullName}' repeats memberPath "
                            + $"'{string.Join(".", aggregate.MemberPath)}'."
                    );
                }
            }
            var consumedAggregatePaths = new HashSet<string>(System.StringComparer.Ordinal);
            var consumedFixedFields = new HashSet<CanonicalFixedField>();
            var consumedDynamicFields = new HashSet<CanonicalDynamicField>();

            foreach (
                CanonicalAggregateField rootManifest in manifestType.AggregateFields.Where(aggregate =>
                    aggregate.MemberPath.Count == 1
                )
            )
            {
                consumedAggregatePaths.Add(string.Join("\u001f", rootManifest.MemberPath));
                (TypeDefinition declaring, FieldDefinition definition)? located = LocateField(
                    scriptType,
                    rootManifest.MemberPath[0]
                );
                if (located is null)
                {
                    throw new WeaverException(
                        $"ECS aggregate field '{rootManifest.Name}' on '{manifestType.FullName}' names "
                            + "a missing compiled root field."
                    );
                }
                (TypeDefinition declaring, FieldDefinition rootField) = located.Value;
                if (declaring.Module != module)
                {
                    throw new WeaverException(
                        $"aggregate root '{rootField.FullName}' is inherited from another assembly; "
                            + "aggregate roots must be declared in the assembly being woven."
                    );
                }
                ValidateAggregateNodeShape(rootField.FieldType, rootManifest, rootField.FullName);

                string rootName = rootManifest.MemberPath[0];
                var leaves = new List<AggregateRootLeaf>();
                var nodes = new Dictionary<string, AggregateNode>(System.StringComparer.Ordinal);

                foreach (
                    CanonicalFixedField fixedField in manifestType.FixedFields.Where(field =>
                        IsNestedUnder(field.MemberPath, rootName)
                    )
                )
                {
                    consumedFixedFields.Add(fixedField);
                    IReadOnlyList<string> relativePath = fixedField.MemberPath.Skip(1).ToArray();
                    IReadOnlyList<ResolvedAggregateSegment> segments = ResolveAggregatePath(
                        module,
                        rootField.FieldType,
                        relativePath,
                        $"aggregate root '{rootField.FullName}' fixed leaf '{fixedField.Name}'"
                    );
                    if (fixedField.TypeTag == ScriptFieldTagContract.ReferenceRid)
                    {
                        _ = ClassifyAggregateFixedLeaf(fixedField, segments[^1].ValueType, rootField);
                    }
                    AddAggregateNodes(nodes, segments);
                    leaves.Add(
                        new AggregateRootLeaf(fixedField.Name, segments, fixedField, fixedOffsets[fixedField], null)
                        {
                            FieldId = manifestType.FieldIds[fixedField.Name],
                        }
                    );
                }

                foreach (
                    CanonicalDynamicField dynamicField in manifestType.DynamicFields.Where(field =>
                        IsNestedUnder(field.MemberPath, rootName)
                    )
                )
                {
                    consumedDynamicFields.Add(dynamicField);
                    IReadOnlyList<string> relativePath = dynamicField.MemberPath.Skip(1).ToArray();
                    IReadOnlyList<ResolvedAggregateSegment> segments = ResolveAggregatePath(
                        module,
                        rootField.FieldType,
                        relativePath,
                        $"aggregate root '{rootField.FullName}' dynamic leaf '{dynamicField.Name}'"
                    );
                    if (ContainsSerializedReferenceRole(dynamicField))
                    {
                        ValidateAggregateDynamicReferenceLeafPlan(
                            module,
                            rootField,
                            dynamicField,
                            segments[^1].ValueType
                        );
                    }
                    AddAggregateNodes(nodes, segments);
                    leaves.Add(
                        new AggregateRootLeaf(dynamicField.Name, segments, null, 0, dynamicField)
                        {
                            FieldId = manifestType.FieldIds[dynamicField.Name],
                        }
                    );
                }

                if (leaves.Count == 0)
                {
                    throw new WeaverException(
                        $"aggregate root '{rootField.FullName}' has no flattened fixed or dynamic leaves."
                    );
                }

                foreach (AggregateNode node in nodes.Values)
                {
                    string fullKey = rootName + "\u001f" + node.Key;
                    if (!aggregateByPath.TryGetValue(fullKey, out CanonicalAggregateField? manifestNode))
                    {
                        throw new WeaverException(
                            $"aggregate root '{rootField.FullName}' is missing aggregateFields metadata "
                                + $"for nested aggregate path '{fullKey.Replace('\u001f', '.')}'; rebuild."
                        );
                    }
                    consumedAggregatePaths.Add(fullKey);
                    ValidateAggregateNodeShape(
                        node.ValueType,
                        manifestNode,
                        $"{rootField.FullName}.{node.Key.Replace('\u001f', '.')}"
                    );
                }

                var candidate = new WovenAggregateField(
                    manifestType.FullName,
                    declaring,
                    rootField,
                    rootManifest,
                    leaves,
                    nodes.Values.OrderBy(node => node.Depth).ThenBy(node => node.Key).ToList()
                );
                if (plan.TryGetValue(rootField, out WovenAggregateField? existing))
                {
                    if (!AggregatePlansEquivalent(existing, candidate))
                    {
                        throw new WeaverException(
                            $"inherited aggregate root '{rootField.FullName}' resolves to incompatible "
                                + $"flattened storage layouts in concrete scripts '{existing.ManifestTypeName}' "
                                + $"and '{manifestType.FullName}'. A single woven property cannot satisfy both."
                        );
                    }
                    continue;
                }
                plan.Add(rootField, candidate);
            }

            CanonicalAggregateField? staleAggregate = manifestType.AggregateFields.FirstOrDefault(aggregate =>
                !consumedAggregatePaths.Contains(string.Join("\u001f", aggregate.MemberPath))
            );
            if (staleAggregate is not null)
            {
                throw new WeaverException(
                    $"ECS aggregate metadata for '{manifestType.FullName}' contains stale or unreachable "
                        + $"memberPath '{string.Join(".", staleAggregate.MemberPath)}'. The generated manifest "
                        + "and compiled assembly are out of step; rebuild."
                );
            }

            CanonicalFixedField? orphanFixed = manifestType.FixedFields.FirstOrDefault(field =>
                field.MemberPath.Count > 1 && !consumedFixedFields.Contains(field)
            );
            CanonicalDynamicField? orphanDynamic = manifestType.DynamicFields.FirstOrDefault(field =>
                field.MemberPath.Count > 1 && !consumedDynamicFields.Contains(field)
            );
            if (orphanFixed is not null || orphanDynamic is not null)
            {
                IReadOnlyList<string> orphanPath = orphanFixed?.MemberPath ?? orphanDynamic!.MemberPath;
                throw new WeaverException(
                    $"ECS flattened field '{string.Join(".", orphanPath)}' on '{manifestType.FullName}' "
                        + "has no reachable aggregate root metadata. The generated manifest and compiled "
                        + "assembly are out of step; rebuild."
                );
            }
        }

        return plan;
    }
}
