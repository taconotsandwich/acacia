// Field scanner: reads a compiled DLL via MetadataLoadContext, finds AcaciaScript
// subclasses with ECS-backed serialized fields, and emits Rust repr(C) structs + binary metadata.
// Unified field model: public fields are ECS-backed unless [NonSerialized].
// [SerializeField] private fields are ECS-backed too. Enums map to underlying integer type.

using System.Reflection;
using System.Runtime.Loader;
using System.Text;
using System.Text.Json;

return FieldScanner.Run(args);

static class FieldScanner
{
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
        var schemaVersion = root.GetProperty("schemaVersion").GetInt32();
        if (schemaVersion != 1)
            throw new InvalidOperationException($"Unsupported ECS field manifest schema version: {schemaVersion}");

        var results = new List<ScannedType>();
        foreach (var typeElement in root.GetProperty("types").EnumerateArray())
        {
            var fullName = typeElement.GetProperty("fullName").GetString()
                ?? throw new InvalidOperationException("ECS field manifest type is missing fullName.");
            var typeId = typeElement.GetProperty("typeId").GetUInt64();

            var syncFields = new List<ScannedField>();
            foreach (var fieldElement in typeElement.GetProperty("fixedFields").EnumerateArray())
            {
                syncFields.Add(new ScannedField(
                    fieldElement.GetProperty("name").GetString()
                        ?? throw new InvalidOperationException($"ECS fixed field in {fullName} is missing name."),
                    new MappedType(
                        fieldElement.GetProperty("rustType").GetString()
                            ?? throw new InvalidOperationException($"ECS fixed field in {fullName} is missing rustType."),
                        fieldElement.GetProperty("size").GetInt32(),
                        fieldElement.GetProperty("align").GetInt32(),
                        (byte)fieldElement.GetProperty("typeTag").GetInt32())));
            }

            var dynamicFields = new List<ScannedDynamicField>();
            foreach (var fieldElement in typeElement.GetProperty("dynamicFields").EnumerateArray())
            {
                dynamicFields.Add(new ScannedDynamicField(
                    fieldElement.GetProperty("name").GetString()
                        ?? throw new InvalidOperationException($"ECS dynamic field in {fullName} is missing name."),
                    new DynamicMappedType(
                        (byte)fieldElement.GetProperty("kind").GetInt32(),
                        (byte)fieldElement.GetProperty("elementTag").GetInt32(),
                        (byte)fieldElement.GetProperty("keyTag").GetInt32(),
                        (byte)fieldElement.GetProperty("valueTag").GetInt32())));
            }

            var layout = ComputeLayout(syncFields);
            results.Add(new ScannedType(fullName, SimpleName(fullName), typeId, syncFields, dynamicFields, layout));
        }

        return results;
    }

    record MappedType(string RustType, int Size, int Align, byte TypeTag);
    record DynamicMappedType(byte Kind, byte ElementTag, byte KeyTag, byte ValueTag);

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
                if (i > 0 && !char.IsUpper(name[i - 1]))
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

                foreach (var fl in type.Layout.Fields)
                {
                    var snakeName = ToSnakeCase(fl.Field.Name);
                    sb.AppendLine($"    pub {snakeName}: {fl.Field.Mapped.RustType},");
                }

                sb.AppendLine("}");
                sb.AppendLine();
                sb.AppendLine("const _: () = {");
                sb.AppendLine($"    assert!(std::mem::size_of::<{structName}>() == {type.Layout.Size});");

                foreach (var fl in type.Layout.Fields)
                {
                    var snakeName = ToSnakeCase(fl.Field.Name);
                    sb.AppendLine($"    assert!(std::mem::offset_of!({structName}, {snakeName}) == {fl.Offset});");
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
        // Format version 2: adds the node/component-ref field tag (18). Must match
        // acacia_scripting_core::field_map::VERSION; the loader rejects mismatches.
        w.Write((ushort)2);
        w.Write((ushort)types.Count);

        foreach (var type in types)
        {
            w.Write(type.TypeId);
            w.Write((uint)type.Layout.Size);
            w.Write((uint)type.Layout.Align);
            w.Write((ushort)type.Layout.Fields.Count);

            foreach (var fl in type.Layout.Fields)
            {
                w.Write(fl.Field.Mapped.TypeTag);
                w.Write((ushort)fl.Offset);

                var nameBytes = Encoding.UTF8.GetBytes(fl.Field.Name);
                w.Write((ushort)nameBytes.Length);
                w.Write(nameBytes);
            }

            w.Write((ushort)type.DynamicFields.Count);
            foreach (var field in type.DynamicFields)
            {
                w.Write(field.Mapped.Kind);
                w.Write(field.Mapped.ElementTag);
                w.Write(field.Mapped.KeyTag);
                w.Write(field.Mapped.ValueTag);

                var nameBytes = Encoding.UTF8.GetBytes(field.Name);
                w.Write((ushort)nameBytes.Length);
                w.Write(nameBytes);
            }
        }

        w.Flush();
        WriteIfChanged(path, ms.ToArray());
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
    record ScannedField(string Name, MappedType Mapped);
    record ScannedDynamicField(string Name, DynamicMappedType Mapped);
    record ScannedType(string FullName, string SimpleName, ulong TypeId, List<ScannedField> Fields, List<ScannedDynamicField> DynamicFields, StructLayout Layout);
}
