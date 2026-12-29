using System.Globalization;
using System.Text;
using System.Text.Json;
using Acacia.Shared;

namespace Acacia.Weaver.ShippedMetadata;

public static partial class ShippedMetadataCompiler
{
    public const ushort FieldMapVersion = 0;

    public static ShippedMetadataArtifacts Compile(IEnumerable<string> assemblyPaths) =>
        Compile(assemblyPaths, referencePaths: null);

    public static ShippedMetadataArtifacts Compile(
        IEnumerable<string> assemblyPaths,
        IEnumerable<string>? referencePaths
    )
    {
        ArgumentNullException.ThrowIfNull(assemblyPaths);
        string[] paths = assemblyPaths.ToArray();
        string[] references = referencePaths is null ? paths : paths.Concat(referencePaths).ToArray();
        return Merge(paths.Select(path => Extract(path, references)));
    }

    public static ShippedMetadataArtifacts Merge(IEnumerable<ShippedAssemblyMetadata> assemblies)
    {
        ArgumentNullException.ThrowIfNull(assemblies);
        ShippedAssemblyMetadata[] candidates = assemblies.ToArray();
        ShippedAssemblyMetadata[] orderedAssemblies = candidates
            .GroupBy(assembly => assembly.AssemblyIdentity, StringComparer.Ordinal)
            .Select(group => DeduplicateAssemblyIdentity(group.Key, group.ToArray()))
            .OrderBy(assembly => assembly.AssemblyIdentity, StringComparer.Ordinal)
            .ToArray();
        if (orderedAssemblies.Length == 0)
            throw new WeaverException("shipped metadata merge requires at least one assembly.");

        CanonicalTypeMetadata[] scriptTypes = orderedAssemblies
            .SelectMany(assembly => assembly.Canonical.ScriptTypes)
            .OrderBy(type => type.FullName, StringComparer.Ordinal)
            .ToArray();
        CanonicalTypeMetadata[] referenceTypes = orderedAssemblies
            .SelectMany(assembly => assembly.Canonical.ReferenceTypes)
            .GroupBy(type => type.FullName, StringComparer.Ordinal)
            .Select(DeduplicateReferenceType)
            .OrderBy(type => type.FullName, StringComparer.Ordinal)
            .ToArray();
        ValidateMergedTypes(scriptTypes, referenceTypes);
        CanonicalReferenceContract[] contracts = MergeContracts(orderedAssemblies);
        ValidateReferenceUnion(referenceTypes, contracts);
        IReadOnlyDictionary<string, CanonicalReferenceContract> contractsByDeclaredType = contracts.ToDictionary(
            contract => contract.DeclaredType,
            StringComparer.Ordinal
        );
        scriptTypes = scriptTypes
            .Select(type => ShippedMetadataCanonicalizer.RecomputeNetworkSchemaId(type, contractsByDeclaredType))
            .ToArray();

        byte[] fieldMap = WriteFieldMap(scriptTypes, referenceTypes, contracts);
        string scriptFields = WriteScriptFields(scriptTypes);
        (string behaviorManifest, string dataManifest, string descriptorManifest) = MergeJsonManifests(
            orderedAssemblies
        );
        string behaviorTaskManifest = MergeBehaviorTaskManifests(
            orderedAssemblies.Select(assembly => (assembly.AssemblyIdentity, assembly.BehaviorTaskManifestJson))
        );
        string zoneSchemaManifest = MergeZoneSchemaManifests(
            orderedAssemblies.Select(assembly => (assembly.AssemblyIdentity, assembly.ZoneSchemaManifestJson))
        );
        ShippedMetadataTypeFingerprint[] fingerprints = scriptTypes
            .Select(type => new ShippedMetadataTypeFingerprint(
                type.FullName,
                type.TypeId,
                type.LayoutFingerprint,
                type.NetworkSchemaId,
                false
            ))
            .Concat(
                referenceTypes.Select(type => new ShippedMetadataTypeFingerprint(
                    type.FullName,
                    type.TypeId,
                    type.LayoutFingerprint,
                    type.NetworkSchemaId,
                    true
                ))
            )
            .OrderBy(type => type.FullName, StringComparer.Ordinal)
            .ToArray();
        return new ShippedMetadataArtifacts(
            fieldMap,
            scriptFields,
            behaviorManifest,
            dataManifest,
            descriptorManifest,
            behaviorTaskManifest,
            zoneSchemaManifest,
            fingerprints
        );
    }

    /// <summary>
    /// One reference implementation described by every assembly that stores it: each consumer
    /// of a type from another assembly lists it, so equal descriptions are one type, and
    /// differing ones are an error.
    /// </summary>
    private static CanonicalTypeMetadata DeduplicateReferenceType(IGrouping<string, CanonicalTypeMetadata> copies)
    {
        CanonicalTypeMetadata first = copies.First();
        if (
            copies.Any(copy =>
                copy.TypeId != first.TypeId
                || copy.LayoutFingerprint != first.LayoutFingerprint
                || copy.NetworkSchemaId != first.NetworkSchemaId
                || !string.Equals(copy.WovenFieldTable, first.WovenFieldTable, StringComparison.Ordinal)
                || !copy.LayoutSignature.AsSpan().SequenceEqual(first.LayoutSignature)
            )
        )
        {
            throw new WeaverException(
                $"shipped metadata merge repeats reference type '{first.FullName}' with " + "differing layouts."
            );
        }
        return first;
    }

    private static ShippedAssemblyMetadata DeduplicateAssemblyIdentity(
        string assemblyIdentity,
        IReadOnlyList<ShippedAssemblyMetadata> copies
    )
    {
        ShippedAssemblyMetadata first = copies.OrderBy(copy => copy.SourcePath, StringComparer.Ordinal).First();
        if (
            copies.Any(copy =>
                copy.ModuleVersionId != first.ModuleVersionId
                || !copy.ContentHash.AsSpan().SequenceEqual(first.ContentHash)
            )
        )
        {
            throw new WeaverException(
                $"shipped metadata assembly identity '{assemblyIdentity}' resolves to conflicting "
                    + "module versions or content."
            );
        }
        return first;
    }

    public static void Write(
        ShippedMetadataArtifacts artifacts,
        string rustOutputDirectory,
        string binaryOutputDirectory
    )
    {
        ArgumentNullException.ThrowIfNull(artifacts);
        WriteArtifactsTransaction(
            artifacts,
            Path.GetFullPath(rustOutputDirectory),
            Path.GetFullPath(binaryOutputDirectory)
        );
    }

    private static void ValidateMergedTypes(
        IReadOnlyList<CanonicalTypeMetadata> scriptTypes,
        IReadOnlyList<CanonicalTypeMetadata> referenceTypes
    )
    {
        var names = new Dictionary<string, string>(StringComparer.Ordinal);
        var ids = new Dictionary<ulong, string>();
        var signatures = new Dictionary<ulong, byte[]>();
        foreach (CanonicalTypeMetadata type in scriptTypes.Concat(referenceTypes))
        {
            if (!names.TryAdd(type.FullName, type.FullName))
                throw new WeaverException($"shipped metadata merge repeats type '{type.FullName}'.");
            RegisterMergedTypeId(ids, type.TypeId, type.FullName);
            if (signatures.TryGetValue(type.LayoutFingerprint, out byte[]? existing))
            {
                if (!existing.AsSpan().SequenceEqual(type.LayoutSignature))
                {
                    throw new WeaverException(
                        $"distinct shipped layouts collide at fingerprint "
                            + $"0x{type.LayoutFingerprint:X16} ('{type.FullName}')."
                    );
                }
            }
            else
            {
                signatures.Add(type.LayoutFingerprint, type.LayoutSignature);
            }
        }
    }

    private static void RegisterMergedTypeId(Dictionary<ulong, string> ids, ulong id, string owner)
    {
        if (ids.TryGetValue(id, out string? existing))
        {
            throw new WeaverException($"shipped metadata type ID 0x{id:X16} is shared by '{existing}' and '{owner}'.");
        }
        ids.Add(id, owner);
    }

    private static CanonicalReferenceContract[] MergeContracts(IReadOnlyList<ShippedAssemblyMetadata> assemblies)
    {
        var merged = new Dictionary<string, Dictionary<string, CanonicalReferenceImplementer>>(StringComparer.Ordinal);
        var implementerIds = new Dictionary<ulong, string>();
        foreach (
            CanonicalReferenceContract contract in assemblies.SelectMany(assembly =>
                assembly.Canonical.ReferenceContracts
            )
        )
        {
            if (!merged.TryGetValue(contract.DeclaredType, out var implementers))
            {
                implementers = new Dictionary<string, CanonicalReferenceImplementer>(StringComparer.Ordinal);
                merged.Add(contract.DeclaredType, implementers);
            }
            foreach (CanonicalReferenceImplementer implementer in contract.Implementers)
            {
                if (
                    implementers.TryGetValue(implementer.FullName, out CanonicalReferenceImplementer? existing)
                    && existing.TypeId != implementer.TypeId
                )
                {
                    throw new WeaverException(
                        $"reference contract '{contract.DeclaredType}' disagrees on "
                            + $"implementer '{implementer.FullName}'."
                    );
                }
                if (
                    implementerIds.TryGetValue(implementer.TypeId, out string? existingName)
                    && !string.Equals(existingName, implementer.FullName, StringComparison.Ordinal)
                )
                {
                    throw new WeaverException(
                        $"reference implementers '{existingName}' and '{implementer.FullName}' "
                            + $"share type ID 0x{implementer.TypeId:X16}."
                    );
                }
                implementerIds[implementer.TypeId] = implementer.FullName;
                implementers[implementer.FullName] = implementer;
            }
        }
        return merged
            .OrderBy(pair => pair.Key, StringComparer.Ordinal)
            .Select(pair => new CanonicalReferenceContract(
                pair.Key,
                pair.Value.Values.OrderBy(implementer => implementer.FullName, StringComparer.Ordinal).ToArray()
            ))
            .ToArray();
    }

    private static void ValidateReferenceUnion(
        IReadOnlyList<CanonicalTypeMetadata> referenceTypes,
        IReadOnlyList<CanonicalReferenceContract> contracts
    )
    {
        Dictionary<string, ulong> types = referenceTypes.ToDictionary(
            type => type.FullName,
            type => type.TypeId,
            StringComparer.Ordinal
        );
        Dictionary<string, ulong> implementers = contracts
            .SelectMany(contract => contract.Implementers)
            .GroupBy(implementer => implementer.FullName, StringComparer.Ordinal)
            .ToDictionary(
                group => group.Key,
                group => group.Select(implementer => implementer.TypeId).Distinct().Single(),
                StringComparer.Ordinal
            );
        if (
            types.Count != implementers.Count
            || types.Any(pair => !implementers.TryGetValue(pair.Key, out ulong id) || id != pair.Value)
        )
        {
            string missingMetadata = string.Join(
                ", ",
                implementers.Keys.Except(types.Keys, StringComparer.Ordinal).Order(StringComparer.Ordinal)
            );
            string unusedMetadata = string.Join(
                ", ",
                types.Keys.Except(implementers.Keys, StringComparer.Ordinal).Order(StringComparer.Ordinal)
            );
            throw new WeaverException(
                "merged reference type metadata does not equal the reference-contract implementer "
                    + $"union (missing metadata: [{missingMetadata}], unused metadata: [{unusedMetadata}])."
            );
        }
    }

    private static byte[] WriteFieldMap(
        IReadOnlyList<CanonicalTypeMetadata> scriptTypes,
        IReadOnlyList<CanonicalTypeMetadata> referenceTypes,
        IReadOnlyList<CanonicalReferenceContract> contracts
    )
    {
        using var stream = new MemoryStream();
        using var writer = new BinaryWriter(stream, Encoding.UTF8, leaveOpen: true);
        writer.Write("ACSF"u8);
        writer.Write(FieldMapVersion);
        WriteCount(writer, contracts.Count, "reference contracts");
        var contractIds = new Dictionary<string, ushort>(StringComparer.Ordinal);
        for (int index = 0; index < contracts.Count; index++)
        {
            CanonicalReferenceContract contract = contracts[index];
            contractIds.Add(contract.DeclaredType, checked((ushort)index));
            WriteString(writer, contract.DeclaredType, "reference contract declared type");
            WriteCount(writer, contract.Implementers.Count, $"{contract.DeclaredType} implementers");
            foreach (CanonicalReferenceImplementer implementer in contract.Implementers)
            {
                WriteString(writer, implementer.FullName, "reference implementer full name");
                writer.Write(implementer.TypeId);
            }
        }

        WriteCount(writer, scriptTypes.Count, "script types");
        foreach (CanonicalTypeMetadata type in scriptTypes)
            WriteType(writer, type, contractIds);

        WriteCount(writer, referenceTypes.Count, "reference types");
        foreach (CanonicalTypeMetadata type in referenceTypes)
        {
            WriteString(writer, type.FullName, "reference type full name");
            writer.Write((byte)1);
            WriteType(writer, type, contractIds);
        }
        writer.Flush();
        return stream.ToArray();
    }

    private static void WriteType(
        BinaryWriter writer,
        CanonicalTypeMetadata type,
        IReadOnlyDictionary<string, ushort> contractIds
    )
    {
        writer.Write(type.TypeId);
        writer.Write(type.LayoutFingerprint);
        writer.Write(type.NetworkSchemaId);
        writer.Write(checked((uint)type.Layout.Size));
        writer.Write(checked((uint)type.Layout.Alignment));

        CanonicalFieldLayout[] fixedFields = type
            .Layout.Fields.OrderBy(field => field.Offset)
            .ThenBy(field => field.Field.Name, StringComparer.Ordinal)
            .ThenBy(field => field.Field.TypeTag)
            .ToArray();
        WriteCount(writer, fixedFields.Length, $"{type.FullName} fixed fields");
        foreach (CanonicalFieldLayout layout in fixedFields)
        {
            CanonicalFixedField field = layout.Field;
            writer.Write(field.TypeTag);
            writer.Write(ReplicationPolicyByte(field.Replicated, field.Predict, field.Interpolate));
            WriteContractId(writer, field.ReferenceContract, contractIds);
            WriteOffset(writer, layout.Offset, $"{type.FullName}.{field.Name}");
            WriteString(writer, field.Name, $"{type.FullName} fixed field name");
            WriteFormerNames(writer, field.FormerNames, $"{type.FullName}.{field.Name}");
        }

        CanonicalDynamicField[] dynamicFields = type
            .DynamicFields.OrderBy(field => field.Name, StringComparer.Ordinal)
            .ToArray();
        WriteCount(writer, dynamicFields.Length, $"{type.FullName} dynamic fields");
        foreach (CanonicalDynamicField field in dynamicFields)
        {
            writer.Write(field.Kind);
            writer.Write(field.ElementTag);
            writer.Write(field.KeyTag);
            writer.Write(field.ValueTag);
            writer.Write(ReplicationPolicyByte(field.Replicated, field.Predict, field.Interpolate));
            WriteContractId(writer, field.ReferenceContract, contractIds);
            WriteString(writer, field.Name, $"{type.FullName} dynamic field name");
            WriteFormerNames(writer, field.FormerNames, $"{type.FullName}.{field.Name}");
            WriteAggregateLayout(writer, field.ElementLayout, contractIds);
            WriteAggregateLayout(writer, field.KeyLayout, contractIds);
            WriteAggregateLayout(writer, field.ValueLayout, contractIds);
        }

        byte[] defaults = SerializeDefaults(fixedFields, dynamicFields);
        writer.Write(checked((uint)defaults.Length));
        writer.Write(defaults);
    }

    private static void WriteFormerNames(BinaryWriter writer, IReadOnlyList<string> formerNames, string owner)
    {
        WriteCount(writer, formerNames.Count, $"{owner} former names");
        foreach (string formerName in formerNames)
            WriteString(writer, formerName, $"{owner} former name");
    }

    private static byte ReplicationPolicyByte(bool replicated, bool predict, bool interpolate) =>
        checked((byte)((replicated ? 1 : 0) | (predict ? 2 : 0) | (interpolate ? 4 : 0)));

    private static void WriteAggregateLayout(
        BinaryWriter writer,
        IReadOnlyList<CanonicalAggregateLeaf> layout,
        IReadOnlyDictionary<string, ushort> contractIds
    )
    {
        WriteCount(writer, layout.Count, "aggregate layout leaves");
        foreach (CanonicalAggregateLeaf leaf in layout)
        {
            writer.Write(leaf.Tag);
            WriteContractId(writer, leaf.ReferenceContract, contractIds);
            WriteString(writer, leaf.Path, "aggregate leaf path");
            WriteFormerNames(writer, leaf.FormerNames, $"aggregate leaf '{leaf.Path}'");
        }
    }

    private static void WriteContractId(
        BinaryWriter writer,
        CanonicalReferenceContract? contract,
        IReadOnlyDictionary<string, ushort> contractIds
    )
    {
        writer.Write(contract is null ? ushort.MaxValue : contractIds[contract.DeclaredType]);
    }

    private static byte[] SerializeDefaults(
        IReadOnlyList<CanonicalFieldLayout> fixedFields,
        IReadOnlyList<CanonicalDynamicField> dynamicFields
    )
    {
        using var stream = new MemoryStream();
        using (var writer = new Utf8JsonWriter(stream))
        {
            writer.WriteStartObject();
            foreach (CanonicalFieldLayout layout in fixedFields)
            {
                writer.WritePropertyName(layout.Field.Name);
                layout.Field.DefaultValue.WriteTo(writer);
            }
            foreach (CanonicalDynamicField field in dynamicFields)
            {
                writer.WritePropertyName(field.Name);
                field.DefaultValue.WriteTo(writer);
            }
            writer.WriteEndObject();
        }
        return stream.ToArray();
    }

    private static string WriteScriptFields(IReadOnlyList<CanonicalTypeMetadata> scriptTypes)
    {
        var builder = new StringBuilder();
        builder.AppendLine("// @generated by acacia-weaver -- do not edit");
        if (scriptTypes.Count == 0)
        {
            builder.AppendLine("// No script types with ECS-backed serialized fields found.");
            return builder.ToString();
        }

        CanonicalTypeMetadata[] emittedTypes = scriptTypes.Where(type => type.Layout.Fields.Count != 0).ToArray();
        Dictionary<string, int> identifierCounts = emittedTypes
            .GroupBy(type => RustTypeIdentifier(SimpleName(type.FullName)), StringComparer.Ordinal)
            .ToDictionary(group => group.Key, group => group.Count(), StringComparer.Ordinal);
        foreach (CanonicalTypeMetadata type in emittedTypes)
        {
            string baseIdentifier = RustTypeIdentifier(SimpleName(type.FullName));
            string structName =
                identifierCounts[baseIdentifier] == 1
                    ? baseIdentifier + "Fields"
                    : baseIdentifier + "_" + type.TypeId.ToString("x16") + "Fields";
            builder.AppendLine();
            builder.AppendLine("#[repr(C)]");
            builder.AppendLine("#[derive(Clone, Copy)]");
            builder.AppendLine($"pub struct {structName} {{");
            string[] fieldNames = RustFieldIdentifiers(type.Layout.Fields);
            for (int index = 0; index < type.Layout.Fields.Count; index++)
            {
                CanonicalFixedField field = type.Layout.Fields[index].Field;
                builder.AppendLine($"    pub {fieldNames[index]}: {field.RustType},");
            }
            builder.AppendLine("}");
            builder.AppendLine();
            builder.AppendLine("const _: () = {");
            builder.AppendLine($"    assert!(std::mem::size_of::<{structName}>() == {type.Layout.Size});");
            for (int index = 0; index < type.Layout.Fields.Count; index++)
            {
                CanonicalFieldLayout field = type.Layout.Fields[index];
                builder.AppendLine(
                    $"    assert!(std::mem::offset_of!({structName}, {fieldNames[index]}) == {field.Offset});"
                );
            }
            builder.AppendLine("};");
        }
        return builder.ToString();
    }

    private static string[] RustFieldIdentifiers(IReadOnlyList<CanonicalFieldLayout> fields)
    {
        var used = new HashSet<string>(StringComparer.Ordinal);
        var result = new string[fields.Count];
        for (int index = 0; index < fields.Count; index++)
        {
            string baseName = RustFieldIdentifier(fields[index].Field.Name);
            string candidate = baseName;
            int suffix = 2;
            while (!used.Add(candidate))
                candidate = $"{baseName}__{suffix++}";
            result[index] = candidate;
        }
        return result;
    }

    private static string RustFieldIdentifier(string canonicalName)
    {
        string snake = AcaciaNaming.ToSnakeCase(canonicalName);
        var builder = new StringBuilder(snake.Length + 8);
        foreach (char character in snake)
        {
            if (character == '.')
            {
                builder.Append("__");
            }
            else if (character <= 0x7f && (char.IsLetterOrDigit(character) || character == '_'))
            {
                builder.Append(character);
            }
            else
            {
                builder.Append("_u");
                builder.Append(((int)character).ToString("x4", CultureInfo.InvariantCulture));
                builder.Append('_');
            }
        }
        string identifier = builder.Length == 0 ? "field" : builder.ToString();
        if (char.IsDigit(identifier[0]) || identifier == "_" || IsRustKeyword(identifier))
            identifier = "field_" + identifier;
        return identifier;
    }

    private static string RustTypeIdentifier(string canonicalName)
    {
        var builder = new StringBuilder(canonicalName.Length + 8);
        foreach (char character in canonicalName)
        {
            if (character <= 0x7f && (char.IsLetterOrDigit(character) || character == '_'))
            {
                builder.Append(character);
            }
            else
            {
                builder.Append('U');
                builder.Append(((int)character).ToString("X4", CultureInfo.InvariantCulture));
            }
        }
        string identifier = builder.Length == 0 ? "Type" : builder.ToString();
        if (char.IsDigit(identifier[0]) || identifier == "_" || IsRustKeyword(identifier))
            identifier = "Type_" + identifier;
        return identifier;
    }

    private static string SimpleName(string fullName)
    {
        int dot = fullName.LastIndexOf('.');
        return (dot >= 0 ? fullName[(dot + 1)..] : fullName).Replace('+', '_');
    }

    private static bool IsRustKeyword(string value) =>
        value
            is "as"
                or "async"
                or "await"
                or "break"
                or "const"
                or "continue"
                or "crate"
                or "dyn"
                or "else"
                or "enum"
                or "extern"
                or "false"
                or "fn"
                or "for"
                or "if"
                or "impl"
                or "in"
                or "let"
                or "loop"
                or "match"
                or "mod"
                or "move"
                or "mut"
                or "pub"
                or "ref"
                or "return"
                or "self"
                or "Self"
                or "static"
                or "struct"
                or "super"
                or "trait"
                or "true"
                or "try"
                or "type"
                or "union"
                or "unsafe"
                or "use"
                or "where"
                or "while"
                or "yield"
                or "abstract"
                or "become"
                or "box"
                or "do"
                or "final"
                or "gen"
                or "macro"
                or "override"
                or "priv"
                or "typeof"
                or "unsized"
                or "virtual";

    private static void WriteCount(BinaryWriter writer, int count, string context)
    {
        if (count is < 0 or >= ushort.MaxValue)
            throw new WeaverException($"{context} count {count} exceeds the field-map limit.");
        writer.Write(checked((ushort)count));
    }

    private static void WriteOffset(BinaryWriter writer, int offset, string context)
    {
        if (offset is < 0 or > ushort.MaxValue)
            throw new WeaverException($"{context} offset {offset} exceeds the field-map limit.");
        writer.Write(checked((ushort)offset));
    }

    private static void WriteString(BinaryWriter writer, string value, string context)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(value);
        if (bytes.Length > ushort.MaxValue)
            throw new WeaverException($"{context} exceeds the field-map string limit.");
        writer.Write(checked((ushort)bytes.Length));
        writer.Write(bytes);
    }
}
