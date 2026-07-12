// Field scanner: reads a compiled DLL via MetadataLoadContext, finds AcaciaScript
// subclasses with ECS-backed serialized fields, and emits Rust repr(C) structs + binary metadata.
// Unified field model: public fields are ECS-backed unless [NonSerialized].
// [SerializeField] private fields are ECS-backed too. Enums map to underlying integer type.

using System.IO.Hashing;
using System.Reflection;
using System.Runtime.Loader;
using System.Text;
using System.Text.Json;

return FieldScanner.Run(args);

static class FieldScanner
{
    const string ReservedScriptMetadataPath = "__acacia";

    public static int Run(string[] args)
    {
        if (!TryParseArgs(args, out var assemblyPath, out var rustOutputDir, out var binOutputDir))
        {
            Console.Error.WriteLine(
                "Usage: FieldScanner --assembly <path> --rust-output <dir> --bin-output <dir>");
            return 1;
        }

        if (!File.Exists(assemblyPath))
        {
            Console.Error.WriteLine($"Assembly not found: {assemblyPath}");
            return 1;
        }

        try
        {
            var scan = ScanAssembly(assemblyPath);
            EmitRust(scan.Types, rustOutputDir);
            EmitBinary(scan.Types, binOutputDir);
            EmitBehaviorManifest(scan.BehaviorManifestJson, binOutputDir);
            EmitDataManifest(scan.DataManifestJson, binOutputDir);
            EmitDescriptorManifest(scan.DescriptorManifestJson, binOutputDir);

            // Partial-success policy: the field/behavior/data/descriptor outputs
            // above are written from metadata-only reflection and always succeed
            // for a well-formed assembly. The descriptor manifest, however, is read
            // by *executing* a property getter in the live assembly (it needs the
            // engine + any native deps loaded). If that execution failed, we still
            // wrote an empty descriptor manifest (forward progress: field_map.bin and
            // the rest are usable, the build links) but exit nonzero so the pipeline
            // surfaces it as a build failure rather than silently shipping an empty
            // manifest -- the silent path that made scripts show no inspector fields.
            if (scan.DescriptorLoadError is { } descriptorError)
            {
                Console.Error.WriteLine(
                    "FieldScanner could not load the built assembly to harvest script field " +
                    "descriptors; descriptor_manifest.json was written empty and scripts will " +
                    "show no editable fields in the inspector until this is resolved.");
                Console.Error.WriteLine($"  assembly: {assemblyPath}");
                WriteFailureDetail(descriptorError);
                return 1;
            }

            return 0;
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine($"FieldScanner failed while scanning {assemblyPath}:");
            WriteFailureDetail(ex);
            return 1;
        }
    }

    /// Print an actionable, type-aware breakdown of a reflection/load failure to
    /// stderr. Generic `ex.Message` hides the real cause for the two failures that
    /// actually bite here: a `ReflectionTypeLoadException` ("Unable to load one or
    /// more of the requested types") carries the real per-type reasons only in its
    /// `LoaderExceptions`, and a missing dependency surfaces as a
    /// `FileNotFoundException`/`FileLoadException` whose `Message` may omit the file
    /// name (it lives in `FileName`/`FusionLog`). Both are walked here so the
    /// console names the missing dependency or the type that failed.
    static void WriteFailureDetail(Exception ex)
    {
        switch (ex)
        {
            case ReflectionTypeLoadException rtle:
                Console.Error.WriteLine($"  reflection type-load failure: {rtle.Message}");
                foreach (var loaderEx in rtle.LoaderExceptions)
                {
                    if (loaderEx is null)
                        continue;
                    Console.Error.WriteLine("  caused by:");
                    WriteFailureDetail(loaderEx);
                }
                break;

            case FileNotFoundException fnf:
                Console.Error.WriteLine(
                    $"  missing assembly: {(string.IsNullOrEmpty(fnf.FileName) ? fnf.Message : fnf.FileName)}");
                if (!string.IsNullOrEmpty(fnf.FusionLog))
                    Console.Error.WriteLine($"  fusion log: {fnf.FusionLog.Trim()}");
                break;

            case FileLoadException fle:
                Console.Error.WriteLine(
                    $"  could not load assembly: {(string.IsNullOrEmpty(fle.FileName) ? fle.Message : fle.FileName)}");
                if (!string.IsNullOrEmpty(fle.FusionLog))
                    Console.Error.WriteLine($"  fusion log: {fle.FusionLog.Trim()}");
                break;

            default:
                Console.Error.WriteLine($"  {ex.GetType().Name}: {ex.Message}");
                break;
        }

        if (ex.InnerException is { } inner && ex is not ReflectionTypeLoadException)
        {
            Console.Error.WriteLine("  inner:");
            WriteFailureDetail(inner);
        }
    }

    // -----------------------------------------------------------------------
    // Argument parsing
    // -----------------------------------------------------------------------

    static bool TryParseArgs(
        string[] args,
        out string assemblyPath,
        out string rustOutputDir,
        out string binOutputDir)
    {
        assemblyPath = "";
        rustOutputDir = "";
        binOutputDir = "";

        for (int i = 0; i < args.Length - 1; i++)
        {
            switch (args[i])
            {
                case "--assembly":
                    assemblyPath = args[++i];
                    break;
                case "--rust-output":
                    rustOutputDir = args[++i];
                    break;
                case "--bin-output":
                    binOutputDir = args[++i];
                    break;
            }
        }

        return assemblyPath.Length > 0 && rustOutputDir.Length > 0 && binOutputDir.Length > 0;
    }

    // -----------------------------------------------------------------------
    // Assembly scanning
    // -----------------------------------------------------------------------

    static ScannedAssembly ScanAssembly(string assemblyPath)
    {
        var runtimeDir = Path.GetDirectoryName(typeof(object).Assembly.Location)!;
        var assemblyDir = Path.GetDirectoryName(Path.GetFullPath(assemblyPath))!;

        // Resolve each assembly by file name, preferring the scanned assembly's
        // own directory over the host runtime. A self-contained publish stages a
        // complete framework next to the game assembly; for a cross-OS publish
        // (e.g. win-x64 scanned on a macOS host) those framework assemblies share
        // an identity with the host runtime's but differ in content, so feeding
        // both directories to the resolver would hand MetadataLoadContext two
        // `System.Runtime` of the same identity and it rejects the second.
        // Preferring assemblyDir keeps reflection self-consistent; reflection
        // reads metadata only and never runs target-arch code, so loading
        // win-x64 metadata on a macOS host is safe.
        var assembliesByName = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        foreach (var dll in Directory.GetFiles(runtimeDir, "*.dll"))
            assembliesByName[Path.GetFileName(dll)] = dll;
        foreach (var dll in Directory.GetFiles(assemblyDir, "*.dll"))
            assembliesByName[Path.GetFileName(dll)] = dll;
        var resolver = new PathAssemblyResolver(assembliesByName.Values.ToArray());

        using var mlc = new MetadataLoadContext(resolver, coreAssemblyName: "System.Runtime");
        var assembly = mlc.LoadFromAssemblyPath(assemblyPath);

        var fieldJson = ReadGeneratedJsonConstant(
            assembly,
            "Acacia.Generated.EcsFieldManifest",
            "Generated ECS field manifest");
        var behaviorJson = ReadGeneratedJsonConstant(
            assembly,
            "Acacia.Generated.BehaviorManifest",
            "Generated behavior manifest");
        // The data-asset manifest is optional: an assembly compiled before the
        // DataAssetGenerator emitted it (or with no data assets at all) yields an
        // empty manifest rather than failing the whole scan, so older DLLs keep
        // producing identical field/behavior outputs.
        var dataJson = ReadOptionalGeneratedJsonConstant(
            assembly,
            "Acacia.Generated.DataAssetManifest")
            ?? "{\"schemaVersion\":1,\"types\":[]}";

        var (descriptorJson, descriptorError) = ReadDescriptorManifestJson(assemblyPath);
        descriptorJson ??= "{\"schemaVersion\":1,\"components\":[]}";

        return new ScannedAssembly(
            ParseManifest(fieldJson), behaviorJson, dataJson, descriptorJson, descriptorError);
    }

    static string ReadGeneratedJsonConstant(Assembly assembly, string typeName, string description)
    {
        var manifestType = assembly.GetType(typeName)
            ?? throw new InvalidOperationException(
                $"{description} not found. The Acacia source generator did not run for this assembly. " +
                "If you're building this project outside of `acacia build`, add a ProjectReference to " +
                "Acacia.SourceGenerator.csproj with OutputItemType=\"Analyzer\" and ReferenceOutputAssembly=\"false\" " +
                "in the script project's .csproj.");
        var jsonField = manifestType.GetField("Json", BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Static)
            ?? throw new InvalidOperationException($"{description} is missing its Json constant.");
        return jsonField.GetRawConstantValue() as string
            ?? throw new InvalidOperationException($"{description} Json constant is not a string.");
    }

    /// Read a baked Json constant that may be absent (an older generator or an
    /// assembly built without the type). Returns null when the type or its Json
    /// constant is missing; throws only when the constant exists but is not a string.
    static string? ReadOptionalGeneratedJsonConstant(Assembly assembly, string typeName)
    {
        var manifestType = assembly.GetType(typeName);
        if (manifestType == null)
            return null;
        var jsonField = manifestType.GetField("Json", BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Static);
        if (jsonField == null)
            return null;
        return jsonField.GetRawConstantValue() as string
            ?? throw new InvalidOperationException($"{typeName} Json constant is not a string.");
    }

    static List<ScannedType> ParseManifest(string json)
    {
        using var doc = JsonDocument.Parse(json);
        var root = doc.RootElement;
        RequireExactProperties(root, "ECS field manifest", "schemaVersion", "types");
        var schemaVersion = root.GetProperty("schemaVersion").GetInt32();
        if (schemaVersion != 4)
            throw new InvalidOperationException($"Unsupported ECS field manifest schema version: {schemaVersion}");

        var results = new List<ScannedType>();
        var registeredTypeIds = new Dictionary<ulong, string>();
        foreach (var typeElement in root.GetProperty("types").EnumerateArray())
        {
            RequireExactProperties(
                typeElement,
                "ECS field manifest type",
                "fullName",
                "typeId",
                "typeAliases",
                "fixedFields",
                "dynamicFields",
                "aggregateFields");
            var fullName = typeElement.GetProperty("fullName").GetString()
                ?? throw new InvalidOperationException("ECS field manifest type is missing fullName.");
            ValidateTypeFullName(fullName, "ECS field manifest type fullName");
            var typeId = typeElement.GetProperty("typeId").GetUInt64();
            RegisterTypeId(registeredTypeIds, typeId, fullName);
            var typeAliasNames = ParseTypeAliases(
                typeElement.GetProperty("typeAliases"), fullName);
            var typeAliasIds = new List<ulong>(typeAliasNames.Count);
            foreach (var alias in typeAliasNames)
            {
                var aliasId = XxHash64.HashToUInt64(Encoding.UTF8.GetBytes(alias));
                RegisterTypeId(registeredTypeIds, aliasId, $"{fullName} alias {alias}");
                typeAliasIds.Add(aliasId);
            }
            typeAliasIds.Sort();

            ValidateAggregateFields(typeElement.GetProperty("aggregateFields"), fullName);

            var syncFields = new List<ScannedField>();
            foreach (var fieldElement in typeElement.GetProperty("fixedFields").EnumerateArray())
            {
                RequireExactProperties(
                    fieldElement,
                    $"ECS fixed field in {fullName}",
                    "name",
                    "rustType",
                    "size",
                    "align",
                    "typeTag",
                    "hasInitializer",
                    "defaultValue",
                    "memberPath",
                    "aliases");
                var fieldName = fieldElement.GetProperty("name").GetString()
                    ?? throw new InvalidOperationException($"ECS fixed field in {fullName} is missing name.");
                var memberPath = ValidateMemberPath(
                    fieldElement.GetProperty("memberPath"), fullName, "fixed field");
                ValidateCanonicalName(fieldName, memberPath, fullName, "fixed field");
                var aliases = ParsePathAliases(
                    fieldElement.GetProperty("aliases"),
                    fieldName,
                    $"ECS fixed field {fieldName} in {fullName}");
                syncFields.Add(new ScannedField(
                    fieldName,
                    aliases,
                    new MappedType(
                        fieldElement.GetProperty("rustType").GetString()
                            ?? throw new InvalidOperationException($"ECS fixed field in {fullName} is missing rustType."),
                        fieldElement.GetProperty("size").GetInt32(),
                        fieldElement.GetProperty("align").GetInt32(),
                        (byte)fieldElement.GetProperty("typeTag").GetInt32()),
                    fieldElement.GetProperty("hasInitializer").GetBoolean(),
                    fieldElement.GetProperty("defaultValue").Clone()));
            }

            var dynamicFields = new List<ScannedDynamicField>();
            foreach (var fieldElement in typeElement.GetProperty("dynamicFields").EnumerateArray())
            {
                RequireExactProperties(
                    fieldElement,
                    $"ECS dynamic field in {fullName}",
                    "name",
                    "kind",
                    "elementTag",
                    "keyTag",
                    "valueTag",
                    "hasInitializer",
                    "defaultValue",
                    "memberPath",
                    "aliases",
                    "elementLayout",
                    "keyLayout",
                    "valueLayout");
                var fieldName = fieldElement.GetProperty("name").GetString()
                    ?? throw new InvalidOperationException($"ECS dynamic field in {fullName} is missing name.");
                RequireNonEmpty(fieldName, $"ECS dynamic field name in {fullName}");
                var memberPath = ValidateMemberPath(
                    fieldElement.GetProperty("memberPath"), fullName, "dynamic field");
                ValidateCanonicalName(fieldName, memberPath, fullName, "dynamic field");
                var aliases = ParsePathAliases(
                    fieldElement.GetProperty("aliases"),
                    fieldName,
                    $"ECS dynamic field {fieldName} in {fullName}");
                var mapped = new DynamicMappedType(
                    ReadByteProperty(fieldElement, "kind", fullName),
                    ReadByteProperty(fieldElement, "elementTag", fullName),
                    ReadByteProperty(fieldElement, "keyTag", fullName),
                    ReadByteProperty(fieldElement, "valueTag", fullName),
                    ParseAggregateLayout(fieldElement.GetProperty("elementLayout"), fullName, "element"),
                    ParseAggregateLayout(fieldElement.GetProperty("keyLayout"), fullName, "key"),
                    ParseAggregateLayout(fieldElement.GetProperty("valueLayout"), fullName, "value"));
                ValidateDynamicMappedType(mapped, fullName, fieldName);
                dynamicFields.Add(new ScannedDynamicField(
                    fieldName,
                    aliases,
                    mapped,
                    fieldElement.GetProperty("hasInitializer").GetBoolean(),
                    fieldElement.GetProperty("defaultValue").Clone()));
            }

            ValidateFieldPathCollisions(syncFields, dynamicFields, fullName);
            var layout = ComputeLayout(syncFields);
            results.Add(new ScannedType(
                fullName,
                SimpleName(fullName),
                typeId,
                typeAliasIds,
                syncFields,
                dynamicFields,
                layout));
        }

        return results;
    }

    record MappedType(string RustType, int Size, int Align, byte TypeTag);
    record AggregateLayoutLeaf(string Path, byte Tag, List<string> Aliases);
    record DynamicMappedType(
        byte Kind,
        byte ElementTag,
        byte KeyTag,
        byte ValueTag,
        List<AggregateLayoutLeaf> ElementLayout,
        List<AggregateLayoutLeaf> KeyLayout,
        List<AggregateLayoutLeaf> ValueLayout);

    static byte ReadByteProperty(JsonElement element, string propertyName, string fullName)
    {
        var value = element.GetProperty(propertyName).GetInt32();
        if (value is < byte.MinValue or > byte.MaxValue)
            throw new InvalidOperationException($"ECS field {propertyName} in {fullName} is outside the byte range.");
        return (byte)value;
    }

    static void ValidateDynamicMappedType(DynamicMappedType mapped, string fullName, string fieldName)
    {
        var context = $"ECS dynamic field {fieldName} in {fullName}";
        static bool IsSupportedScalar(byte tag) => tag <= 18;
        static void ValidateRole(byte tag, List<AggregateLayoutLeaf> layout, string role, string context)
        {
            if (tag == 19)
            {
                if (layout.Count == 0)
                    throw new InvalidOperationException($"{context} aggregate {role} role requires a nonempty layout.");
                return;
            }
            if (!IsSupportedScalar(tag))
                throw new InvalidOperationException($"{context} uses unsupported {role} tag {tag}.");
            if (layout.Count != 0)
                throw new InvalidOperationException($"{context} non-aggregate {role} role requires an empty layout.");
        }
        static void ValidateUnused(byte tag, List<AggregateLayoutLeaf> layout, string role, string context)
        {
            if (tag != 0 || layout.Count != 0)
                throw new InvalidOperationException($"{context} unused {role} role must use tag 0 and an empty layout.");
        }

        switch (mapped.Kind)
        {
            case 0:
                ValidateUnused(mapped.ElementTag, mapped.ElementLayout, "element", context);
                ValidateUnused(mapped.KeyTag, mapped.KeyLayout, "key", context);
                if (mapped.ValueTag == 19)
                    throw new InvalidOperationException($"{context} scalar kind cannot use aggregate tag 19.");
                ValidateRole(mapped.ValueTag, mapped.ValueLayout, "value", context);
                break;
            case 1:
            case 2:
                ValidateRole(mapped.ElementTag, mapped.ElementLayout, "element", context);
                ValidateUnused(mapped.KeyTag, mapped.KeyLayout, "key", context);
                ValidateUnused(mapped.ValueTag, mapped.ValueLayout, "value", context);
                break;
            case 3:
                ValidateUnused(mapped.ElementTag, mapped.ElementLayout, "element", context);
                if (mapped.KeyTag is 17 or 18)
                    throw new InvalidOperationException($"{context} cannot use a direct reference dictionary key.");
                ValidateRole(mapped.KeyTag, mapped.KeyLayout, "key", context);
                ValidateRole(mapped.ValueTag, mapped.ValueLayout, "value", context);
                break;
            case 4:
                ValidateRole(mapped.ElementTag, mapped.ElementLayout, "element", context);
                ValidateUnused(mapped.KeyTag, mapped.KeyLayout, "key", context);
                ValidateUnused(mapped.ValueTag, mapped.ValueLayout, "value", context);
                break;
            default:
                throw new InvalidOperationException($"{context} uses unsupported kind {mapped.Kind}.");
        }
    }

    static List<AggregateLayoutLeaf> ParseAggregateLayout(
        JsonElement element,
        string fullName,
        string role)
    {
        if (element.ValueKind != JsonValueKind.Array)
            throw new InvalidOperationException($"ECS dynamic field {role}Layout in {fullName} must be an array.");

        var result = new List<AggregateLayoutLeaf>();
        foreach (var leaf in element.EnumerateArray())
        {
            RequireExactProperties(
                leaf,
                $"ECS aggregate {role} leaf in {fullName}",
                "path",
                "tag",
                "aliases");
            var path = leaf.GetProperty("path").GetString()
                ?? throw new InvalidOperationException($"ECS aggregate {role} leaf in {fullName} is missing path.");
            ValidateDottedPath(path, $"ECS aggregate {role} leaf in {fullName}");
            var tagValue = leaf.GetProperty("tag").GetInt32();
            if (tagValue is < 0 or > 18)
                throw new InvalidOperationException($"ECS aggregate {role} leaf {path} in {fullName} has an invalid tag.");
            var aliases = ParsePathAliases(
                leaf.GetProperty("aliases"),
                path,
                $"ECS aggregate {role} leaf {path} in {fullName}");
            result.Add(new AggregateLayoutLeaf(path, (byte)tagValue, aliases));
        }
        ValidateAcceptedPathCollisions(
            result.SelectMany(leaf => AcceptedPaths(leaf.Path, leaf.Aliases, leaf.Path)),
            $"ECS aggregate {role} layout in {fullName}",
            rejectPrefixes: true);
        return result;
    }

    static void ValidateAggregateFields(JsonElement element, string fullName)
    {
        if (element.ValueKind != JsonValueKind.Array)
            throw new InvalidOperationException($"ECS aggregateFields in {fullName} must be an array.");
        var acceptedPaths = new List<AcceptedPath>();
        foreach (var aggregate in element.EnumerateArray())
        {
            RequireExactProperties(
                aggregate,
                $"ECS aggregate field in {fullName}",
                "name",
                "memberPath",
                "aliases",
                "typeName",
                "isValueType");
            var name = aggregate.GetProperty("name").GetString()
                ?? throw new InvalidOperationException($"ECS aggregate field in {fullName} is missing name.");
            RequireNonEmpty(name, $"ECS aggregate field name in {fullName}");
            var memberPath = ValidateMemberPath(
                aggregate.GetProperty("memberPath"), fullName, "aggregate field");
            ValidateCanonicalName(name, memberPath, fullName, "aggregate field");
            var aliases = ParsePathAliases(
                aggregate.GetProperty("aliases"),
                name,
                $"ECS aggregate field {name} in {fullName}");
            acceptedPaths.AddRange(AcceptedPaths(name, aliases, name));
            var typeName = aggregate.GetProperty("typeName").GetString()
                ?? throw new InvalidOperationException($"ECS aggregate field {name} in {fullName} is missing typeName.");
            RequireNonEmpty(typeName, $"ECS aggregate field {name} typeName in {fullName}");
            _ = aggregate.GetProperty("isValueType").GetBoolean();
        }
        ValidateAcceptedPathCollisions(
            acceptedPaths,
            $"ECS aggregate fields in {fullName}",
            rejectPrefixes: false);
    }

    record AcceptedPath(string Path, string Owner);

    static IEnumerable<AcceptedPath> AcceptedPaths(
        string canonical,
        IReadOnlyList<string> aliases,
        string owner)
    {
        yield return new AcceptedPath(canonical, owner);
        foreach (var alias in aliases)
            yield return new AcceptedPath(alias, owner);
    }

    static List<string> ParsePathAliases(
        JsonElement element,
        string canonical,
        string context)
    {
        if (element.ValueKind != JsonValueKind.Array)
            throw new InvalidOperationException($"{context} aliases must be an array.");
        var aliases = new List<string>();
        var seen = new HashSet<string>(StringComparer.Ordinal);
        foreach (var aliasElement in element.EnumerateArray())
        {
            if (aliasElement.ValueKind != JsonValueKind.String)
                throw new InvalidOperationException($"{context} aliases must contain strings.");
            var alias = aliasElement.GetString()!;
            ValidateDottedPath(alias, $"{context} alias");
            if (string.Equals(alias, canonical, StringComparison.Ordinal))
                throw new InvalidOperationException($"{context} alias {alias} equals its canonical path.");
            if (!seen.Add(alias))
                throw new InvalidOperationException($"{context} repeats alias {alias}.");
            aliases.Add(alias);
        }
        ValidateStrictOrdinalOrder(aliases, $"{context} aliases");
        return aliases;
    }

    static List<string> ParseTypeAliases(JsonElement element, string fullName)
    {
        if (element.ValueKind != JsonValueKind.Array)
            throw new InvalidOperationException($"ECS field manifest type {fullName} typeAliases must be an array.");
        var aliases = new List<string>();
        var seen = new HashSet<string>(StringComparer.Ordinal);
        foreach (var aliasElement in element.EnumerateArray())
        {
            if (aliasElement.ValueKind != JsonValueKind.String)
                throw new InvalidOperationException($"ECS field manifest type {fullName} typeAliases must contain strings.");
            var alias = aliasElement.GetString()!;
            ValidateTypeFullName(alias, $"ECS field manifest type {fullName} alias");
            if (string.Equals(alias, fullName, StringComparison.Ordinal))
                throw new InvalidOperationException($"ECS field manifest type {fullName} alias equals its canonical name.");
            if (!seen.Add(alias))
                throw new InvalidOperationException($"ECS field manifest type {fullName} repeats alias {alias}.");
            aliases.Add(alias);
        }
        ValidateStrictOrdinalOrder(
            aliases,
            $"ECS field manifest type {fullName} typeAliases");
        return aliases;
    }

    static void ValidateStrictOrdinalOrder(IReadOnlyList<string> values, string context)
    {
        for (var index = 1; index < values.Count; index++)
        {
            if (string.CompareOrdinal(values[index - 1], values[index]) >= 0)
            {
                throw new InvalidOperationException(
                    $"{context} must be in strict ordinal order.");
            }
        }
    }

    static void RegisterTypeId(
        Dictionary<ulong, string> registered,
        ulong typeId,
        string owner)
    {
        if (registered.TryGetValue(typeId, out var existing))
        {
            throw new InvalidOperationException(
                $"ECS field manifest type ID {typeId} for {owner} collides with {existing}.");
        }
        registered.Add(typeId, owner);
    }

    static void ValidateFieldPathCollisions(
        IReadOnlyList<ScannedField> fixedFields,
        IReadOnlyList<ScannedDynamicField> dynamicFields,
        string fullName)
    {
        var accepted = fixedFields
            .SelectMany(field => AcceptedPaths(field.Name, field.Aliases, $"fixed field {field.Name}"))
            .Concat(dynamicFields.SelectMany(
                field => AcceptedPaths(field.Name, field.Aliases, $"dynamic field {field.Name}")))
            .ToList();
        var reserved = accepted.FirstOrDefault(path => UsesReservedScriptMetadataPath(path.Path));
        if (reserved is not null)
        {
            throw new InvalidOperationException(
                $"ECS serialized fields in {fullName} contain accepted path {reserved.Path} in " +
                $"the reserved script metadata namespace {ReservedScriptMetadataPath}.");
        }
        ValidateAcceptedPathCollisions(
            accepted,
            $"ECS serialized fields in {fullName}",
            rejectPrefixes: true);
    }

    static bool UsesReservedScriptMetadataPath(string path) =>
        string.Equals(path, ReservedScriptMetadataPath, StringComparison.Ordinal) ||
        path.StartsWith(ReservedScriptMetadataPath + ".", StringComparison.Ordinal);

    static void ValidateAcceptedPathCollisions(
        IEnumerable<AcceptedPath> acceptedPaths,
        string context,
        bool rejectPrefixes)
    {
        var paths = acceptedPaths.ToList();
        var exact = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (var accepted in paths)
        {
            if (exact.TryGetValue(accepted.Path, out var existing))
            {
                throw new InvalidOperationException(
                    $"{context} has colliding path {accepted.Path} for {existing} and {accepted.Owner}.");
            }
            exact.Add(accepted.Path, accepted.Owner);
        }

        if (!rejectPrefixes)
            return;
        var sorted = paths
            .OrderBy(path => path.Path, StringComparer.Ordinal)
            .ToList();
        for (var index = 1; index < sorted.Count; index++)
        {
            if (IsDottedPrefix(sorted[index - 1].Path, sorted[index].Path))
            {
                throw new InvalidOperationException(
                    $"{context} has prefix-conflicting paths {sorted[index - 1].Path} and {sorted[index].Path}.");
            }
        }
    }

    static bool IsDottedPrefix(string prefix, string path) =>
        path.Length > prefix.Length &&
        path.StartsWith(prefix, StringComparison.Ordinal) &&
        path[prefix.Length] == '.';

    static List<string> ValidateMemberPath(JsonElement element, string fullName, string context)
    {
        if (element.ValueKind != JsonValueKind.Array)
            throw new InvalidOperationException($"ECS {context} memberPath in {fullName} must be an array.");
        var path = new List<string>();
        foreach (var segment in element.EnumerateArray())
        {
            var text = segment.GetString()
                ?? throw new InvalidOperationException($"ECS {context} memberPath in {fullName} must contain strings.");
            RequireNonEmpty(text, $"ECS {context} memberPath segment in {fullName}");
            if (text.Contains('.'))
                throw new InvalidOperationException($"ECS {context} memberPath segment in {fullName} must not contain '.'.");
            ValidateIdentifierSegment(text, $"ECS {context} memberPath segment in {fullName}");
            path.Add(text);
        }
        if (path.Count == 0)
            throw new InvalidOperationException($"ECS {context} memberPath in {fullName} must not be empty.");
        return path;
    }

    static void ValidateCanonicalName(
        string name,
        IReadOnlyList<string> memberPath,
        string fullName,
        string context)
    {
        var canonical = string.Join('.', memberPath);
        if (!string.Equals(name, canonical, StringComparison.Ordinal))
        {
            throw new InvalidOperationException(
                $"ECS {context} name {name} in {fullName} does not match canonical memberPath {canonical}.");
        }
    }

    static void ValidateDottedPath(string path, string context)
    {
        RequireNonEmpty(path, context);
        var segments = path.Split('.');
        if (segments.Any(string.IsNullOrEmpty))
            throw new InvalidOperationException($"{context} has invalid dotted path {path}.");
        foreach (var segment in segments)
            ValidateIdentifierSegment(segment, context);
    }

    static void ValidateTypeFullName(string fullName, string context)
    {
        ValidateDottedPath(fullName, context);
    }

    static void ValidateIdentifierSegment(string segment, string context)
    {
        if (segment.Length == 0 ||
            !(segment[0] == '_' || char.IsLetter(segment[0])))
        {
            throw new InvalidOperationException(
                $"{context} has invalid identifier segment {segment}.");
        }
        for (var index = 1; index < segment.Length; index++)
        {
            var character = segment[index];
            var category = char.GetUnicodeCategory(character);
            if (character != '_' &&
                !char.IsLetterOrDigit(character) &&
                category is not System.Globalization.UnicodeCategory.ConnectorPunctuation and
                    not System.Globalization.UnicodeCategory.NonSpacingMark and
                    not System.Globalization.UnicodeCategory.SpacingCombiningMark and
                    not System.Globalization.UnicodeCategory.Format)
            {
                throw new InvalidOperationException(
                    $"{context} has invalid identifier segment {segment}.");
            }
        }
    }

    static void RequireNonEmpty(string value, string context)
    {
        if (string.IsNullOrWhiteSpace(value))
            throw new InvalidOperationException($"{context} must not be empty.");
    }

    static void RequireExactProperties(JsonElement element, string context, params string[] expected)
    {
        if (element.ValueKind != JsonValueKind.Object)
            throw new InvalidOperationException($"{context} must be a JSON object.");
        var actual = element.EnumerateObject().Select(property => property.Name).ToArray();
        if (actual.Length != expected.Length ||
            !new HashSet<string>(actual, StringComparer.Ordinal).SetEquals(expected))
        {
            throw new InvalidOperationException($"{context} has an invalid property set.");
        }
    }

    // -----------------------------------------------------------------------
    // Layout computation (repr(C) rules)
    // -----------------------------------------------------------------------

    record FieldLayout(int Offset, ScannedField Field);
    record StructLayout(int Size, int Align, List<FieldLayout> Fields);

    static StructLayout ComputeLayout(List<ScannedField> fields)
    {
        int offset = 0;
        int maxAlign = 1;
        var layouts = new List<FieldLayout>();

        foreach (var field in fields)
        {
            int align = field.Mapped.Align;
            if (align > maxAlign)
                maxAlign = align;

            int padding = (align - (offset % align)) % align;
            offset += padding;

            layouts.Add(new FieldLayout(offset, field));
            offset += field.Mapped.Size;
        }

        int tailPadding = (maxAlign - (offset % maxAlign)) % maxAlign;
        offset += tailPadding;

        return new StructLayout(offset, maxAlign, layouts);
    }

    // -----------------------------------------------------------------------
    // Naming helpers
    // -----------------------------------------------------------------------

    static string SimpleName(string fullName)
    {
        int dot = fullName.LastIndexOf('.');
        var name = dot >= 0 ? fullName[(dot + 1)..] : fullName;
        return name.Replace('+', '_');
    }

    static string ToSnakeCase(string name)
    {
        var sb = new StringBuilder(name.Length + 4);
        for (int i = 0; i < name.Length; i++)
        {
            char c = name[i];
            if (char.IsUpper(c))
            {
                if (i > 0 && char.IsLetterOrDigit(name[i - 1]) && !char.IsUpper(name[i - 1]))
                    sb.Append('_');
                else if (i > 0 && i + 1 < name.Length && char.IsUpper(name[i - 1]) && char.IsLower(name[i + 1]))
                    sb.Append('_');
                sb.Append(char.ToLowerInvariant(c));
            }
            else
            {
                sb.Append(c);
            }
        }
        return sb.ToString();
    }

    static List<string> RustFieldIdentifiers(IReadOnlyList<FieldLayout> fields)
    {
        var used = new HashSet<string>(StringComparer.Ordinal);
        var result = new List<string>(fields.Count);
        foreach (var field in fields)
        {
            var baseName = RustIdentifierBase(field.Field.Name);
            var candidate = baseName;
            var suffix = 2;
            while (!used.Add(candidate))
                candidate = $"{baseName}__{suffix++}";
            result.Add(candidate);
        }
        return result;
    }

    static string RustIdentifierBase(string canonicalName)
    {
        var snake = ToSnakeCase(canonicalName);
        var sb = new StringBuilder(snake.Length + 8);
        foreach (var character in snake)
        {
            if (character == '.')
            {
                sb.Append("__");
            }
            else if (character <= 0x7f && (char.IsLetterOrDigit(character) || character == '_'))
            {
                sb.Append(character);
            }
            else
            {
                sb.Append("_u");
                sb.Append(((int)character).ToString("x4", System.Globalization.CultureInfo.InvariantCulture));
                sb.Append('_');
            }
        }

        var identifier = sb.Length == 0 ? "field" : sb.ToString();
        if (char.IsDigit(identifier[0]) || identifier == "_" || IsRustKeyword(identifier))
            identifier = "field_" + identifier;
        return identifier;
    }

    static bool IsRustKeyword(string value) => value is
        "as" or "async" or "await" or "break" or "const" or "continue" or "crate" or
        "dyn" or "else" or "enum" or "extern" or "false" or "fn" or "for" or "if" or
        "impl" or "in" or "let" or "loop" or "match" or "mod" or "move" or "mut" or
        "pub" or "ref" or "return" or "self" or "static" or "struct" or "super" or
        "trait" or "true" or "try" or "type" or "union" or "unsafe" or "use" or
        "where" or "while" or "yield" or "abstract" or "become" or "box" or "do" or
        "final" or "macro" or "override" or "priv" or "typeof" or "unsized" or "virtual";

    // -----------------------------------------------------------------------
    // Rust output
    // -----------------------------------------------------------------------

    static void EmitRust(List<ScannedType> types, string outputDir)
    {
        Directory.CreateDirectory(outputDir);
        var path = Path.Combine(outputDir, "script_fields.rs");

        var sb = new StringBuilder();
        sb.AppendLine("// @generated by acacia-field-scanner -- do not edit");

        if (types.Count == 0)
        {
            sb.AppendLine("// No script types with ECS-backed serialized fields found.");
        }
        else
        {
            foreach (var type in types)
            {
                var structName = type.SimpleName + "Fields";
                sb.AppendLine();
                if (type.Fields.Count == 0)
                    continue;

                sb.AppendLine("#[repr(C)]");
                sb.AppendLine("#[derive(Clone, Copy)]");
                sb.AppendLine($"pub struct {structName} {{");

                var rustFieldNames = RustFieldIdentifiers(type.Layout.Fields);
                for (var i = 0; i < type.Layout.Fields.Count; i++)
                {
                    var fl = type.Layout.Fields[i];
                    sb.AppendLine($"    pub {rustFieldNames[i]}: {fl.Field.Mapped.RustType},");
                }

                sb.AppendLine("}");
                sb.AppendLine();
                sb.AppendLine("const _: () = {");
                sb.AppendLine($"    assert!(std::mem::size_of::<{structName}>() == {type.Layout.Size});");

                for (var i = 0; i < type.Layout.Fields.Count; i++)
                {
                    var fl = type.Layout.Fields[i];
                    sb.AppendLine($"    assert!(std::mem::offset_of!({structName}, {rustFieldNames[i]}) == {fl.Offset});");
                }

                sb.AppendLine("};");
            }
        }

        WriteIfChanged(path, sb.ToString());
    }

    // -----------------------------------------------------------------------
    // Binary output
    // -----------------------------------------------------------------------

    static void EmitBinary(List<ScannedType> types, string outputDir)
    {
        Directory.CreateDirectory(outputDir);
        var path = Path.Combine(outputDir, "field_map.bin");

        using var ms = new MemoryStream();
        using var w = new BinaryWriter(ms, Encoding.UTF8, leaveOpen: true);

        w.Write("ACSF"u8);
        // Format version 5: appends type, field, and aggregate-role aliases. Must match
        // acacia_scripting_core::field_map::VERSION; the loader rejects mismatches.
        w.Write((ushort)5);
        w.Write((ushort)types.Count);

        foreach (var type in types)
        {
            w.Write(type.TypeId);
            if (type.TypeAliasIds.Count > ushort.MaxValue)
                throw new InvalidOperationException($"ECS type {type.FullName} contains too many aliases.");
            w.Write((ushort)type.TypeAliasIds.Count);
            foreach (var aliasId in type.TypeAliasIds)
                w.Write(aliasId);
            w.Write((uint)type.Layout.Size);
            w.Write((uint)type.Layout.Align);
            w.Write((ushort)type.Layout.Fields.Count);

            foreach (var fl in type.Layout.Fields)
            {
                w.Write(fl.Field.Mapped.TypeTag);
                w.Write((ushort)fl.Offset);

                WriteString(w, fl.Field.Name, "ECS fixed field name");
                WriteAliases(w, fl.Field.Aliases, $"ECS fixed field {fl.Field.Name}");
            }

            w.Write((ushort)type.DynamicFields.Count);
            foreach (var field in type.DynamicFields)
            {
                w.Write(field.Mapped.Kind);
                w.Write(field.Mapped.ElementTag);
                w.Write(field.Mapped.KeyTag);
                w.Write(field.Mapped.ValueTag);

                WriteString(w, field.Name, "ECS dynamic field name");
                WriteAliases(w, field.Aliases, $"ECS dynamic field {field.Name}");
                WriteAggregateLayout(w, field.Mapped.ElementLayout);
                WriteAggregateLayout(w, field.Mapped.KeyLayout);
                WriteAggregateLayout(w, field.Mapped.ValueLayout);
            }

            var defaultsJson = SerializeDefaults(type);
            var defaultsBytes = Encoding.UTF8.GetBytes(defaultsJson);
            w.Write((uint)defaultsBytes.Length);
            w.Write(defaultsBytes);
        }

        w.Flush();
        WriteIfChanged(path, ms.ToArray());
    }

    static void WriteAggregateLayout(BinaryWriter writer, List<AggregateLayoutLeaf> layout)
    {
        if (layout.Count > ushort.MaxValue)
            throw new InvalidOperationException("ECS aggregate layout contains too many leaves.");
        writer.Write((ushort)layout.Count);
        foreach (var leaf in layout)
        {
            writer.Write(leaf.Tag);
            WriteString(writer, leaf.Path, "ECS aggregate leaf path");
            WriteAliases(writer, leaf.Aliases, $"ECS aggregate leaf {leaf.Path}");
        }
    }

    static void WriteAliases(BinaryWriter writer, IReadOnlyList<string> aliases, string context)
    {
        if (aliases.Count > ushort.MaxValue)
            throw new InvalidOperationException($"{context} contains too many aliases.");
        writer.Write((ushort)aliases.Count);
        foreach (var alias in aliases)
            WriteString(writer, alias, $"{context} alias");
    }

    static void WriteString(BinaryWriter writer, string value, string context)
    {
        var bytes = Encoding.UTF8.GetBytes(value);
        if (bytes.Length > ushort.MaxValue)
            throw new InvalidOperationException($"{context} {value} is too long.");
        writer.Write((ushort)bytes.Length);
        writer.Write(bytes);
    }

    static string SerializeDefaults(ScannedType type)
    {
        using var ms = new MemoryStream();
        using (var writer = new Utf8JsonWriter(ms))
        {
            writer.WriteStartObject();
            foreach (var field in type.Fields)
            {
                writer.WritePropertyName(field.Name);
                field.DefaultValue.WriteTo(writer);
            }
            foreach (var field in type.DynamicFields)
            {
                writer.WritePropertyName(field.Name);
                field.DefaultValue.WriteTo(writer);
            }
            writer.WriteEndObject();
        }
        return Encoding.UTF8.GetString(ms.ToArray());
    }

    static void EmitBehaviorManifest(string json, string outputDir)
    {
        Directory.CreateDirectory(outputDir);
        var path = Path.Combine(outputDir, "behavior_manifest.json");
        WriteIfChanged(path, json + Environment.NewLine);
    }

    static void EmitDataManifest(string json, string outputDir)
    {
        Directory.CreateDirectory(outputDir);
        var path = Path.Combine(outputDir, "data_manifest.json");
        WriteIfChanged(path, json + Environment.NewLine);
    }

    static void EmitDescriptorManifest(string json, string outputDir)
    {
        Directory.CreateDirectory(outputDir);
        var path = Path.Combine(outputDir, "descriptor_manifest.json");
        WriteIfChanged(path, json + Environment.NewLine);
    }

    // Loads the assembly in an isolated AssemblyLoadContext to invoke the
    // GeneratedDescriptorManifest.DescriptorManifestJson property getter.
    //
    // Returns the descriptor JSON on success. On failure returns `(null, error)`:
    // the second item carries the *real* exception so the caller can write an
    // actionable message and exit nonzero. The previous version swallowed every
    // exception and returned null, which collapsed "older assembly with no
    // descriptor type" (legitimately empty) and "assembly failed to load because a
    // dependency is missing" (a real failure) into the same silent empty manifest --
    // the dogfooding silent path that left scripts with no inspector fields and no
    // diagnostic. A genuinely-absent descriptor type still returns `(null, null)`
    // (not an error: an older generator simply did not bake one).
    static (string? Json, Exception? Error) ReadDescriptorManifestJson(string assemblyPath)
    {
        var assemblyDir = Path.GetDirectoryName(Path.GetFullPath(assemblyPath))!;
        var alc = new AssemblyLoadContext("descriptor-reader", isCollectible: true);
        alc.Resolving += (context, name) =>
        {
            var candidate = Path.Combine(assemblyDir, name.Name + ".dll");
            return File.Exists(candidate) ? context.LoadFromAssemblyPath(candidate) : null;
        };
        try
        {
            var asm = alc.LoadFromAssemblyPath(assemblyPath);
            var type = asm.GetType("Acacia.Engine.GeneratedDescriptorManifest");
            if (type == null)
                return (null, null);
            var prop = type.GetProperty(
                "DescriptorManifestJson",
                BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic);
            return (prop?.GetValue(null) as string, null);
        }
        catch (TargetInvocationException tie) when (tie.InnerException is not null)
        {
            // The getter itself threw; surface the underlying cause, not the wrapper.
            return (null, tie.InnerException);
        }
        catch (Exception ex)
        {
            return (null, ex);
        }
        finally
        {
            alc.Unload();
        }
    }

    // -----------------------------------------------------------------------
    // Incremental write helpers
    // -----------------------------------------------------------------------

    static void WriteIfChanged(string path, string content)
    {
        if (File.Exists(path))
        {
            var existing = File.ReadAllText(path);
            if (existing == content)
                return;
        }

        File.WriteAllText(path, content);
        Console.WriteLine($"Updated: {path}");
    }

    static void WriteIfChanged(string path, byte[] content)
    {
        if (File.Exists(path))
        {
            var existing = File.ReadAllBytes(path);
            if (existing.AsSpan().SequenceEqual(content))
                return;
        }

        File.WriteAllBytes(path, content);
        Console.WriteLine($"Updated: {path}");
    }

    // -----------------------------------------------------------------------
    // Data types
    // -----------------------------------------------------------------------

    record ScannedAssembly(List<ScannedType> Types, string BehaviorManifestJson, string DataManifestJson, string DescriptorManifestJson, Exception? DescriptorLoadError);
    record ScannedField(
        string Name,
        List<string> Aliases,
        MappedType Mapped,
        bool HasInitializer,
        JsonElement DefaultValue);
    record ScannedDynamicField(
        string Name,
        List<string> Aliases,
        DynamicMappedType Mapped,
        bool HasInitializer,
        JsonElement DefaultValue);
    record ScannedType(
        string FullName,
        string SimpleName,
        ulong TypeId,
        List<ulong> TypeAliasIds,
        List<ScannedField> Fields,
        List<ScannedDynamicField> DynamicFields,
        StructLayout Layout);
}
