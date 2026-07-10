using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.Json;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

/// <summary>
/// Weaves every serialized script field with a fixed blob layout — Tier-1 value
/// fields AND the asset/node/component reference fields — into an ECS-blob-backed
/// property.
/// </summary>
/// <remarks>
/// For each <c>AcaciaScript</c> subclass the source generator recorded in the
/// baked <c>Acacia.Generated.EcsFieldManifest</c>, and for each of that type's
/// fixed fields, this pass:
/// <list type="bullet">
/// <item><description>removes the backing field;</description></item>
/// <item><description>adds a property with the field's <em>exact</em> name whose
/// getter and setter read and write the entity's ECS field blob at the field's
/// baked byte offset. A <em>value</em> field (numeric, bool, enum, or vector —
/// type tags 0..12) goes through <c>AcaciaScript.GetScriptFieldBlobSpan()</c> and
/// <c>System.Runtime.CompilerServices.Unsafe.ReadUnaligned/WriteUnaligned</c>. A
/// <em>reference</em> field (asset tag 17, node/component tag 18) is stored as a
/// 16-byte GUID slot and goes through the typed <c>AcaciaScript.Read*RefField</c>/
/// <c>Write*RefField</c> helpers, which materialize the live object on read
/// (<c>AssetRef&lt;T&gt;.From</c>, <c>World.TryGetNode</c>, <c>node.TryGet&lt;T&gt;</c>)
/// and store the target's stable id on write. Either way, the debugger,
/// reflection, and JSON observe the live blob value and a stale
/// <c>Type.GetField(name)</c> returns <c>null</c> (the intended loud break);</description></item>
/// <item><description>rewrites every <c>ldfld</c>/<c>stfld</c> of the field in the
/// whole module to the property accessors — including the declaring type's own
/// methods and, crucially, its constructors, where a field-initializer store is
/// discarded (the blob, filled from the scene TOML or zeroed on a fresh attach,
/// is authoritative, so a constructor must not write a not-yet-attached blob);</description></item>
/// <item><description>errors loudly on <c>ldflda</c> of a woven field (taking a
/// field by address is the read-modify-writeback shape a later stage handles).</description></item>
/// </list>
/// The field offsets are computed from the same manifest and the same repr(C)
/// layout the FieldScanner runs, so the woven property offset, the FieldScanner's
/// <c>field_map.bin</c> offset, and the native blob offset all agree by
/// construction. Because reference slots are blob-authoritative, their values
/// survive an ALC hot-reload in native ECS storage and the native instantiate
/// pass remaps stored NodeIds directly, with no managed copy-sync. The per-type
/// woven table (name, offset, size, tag) is recorded in an
/// <c>[AcaciaWovenFields]</c> attribute on each rewritten type.
/// </remarks>
public sealed class Tier1FieldWeavePass : IWeaverPass
{
    private const string EngineAssemblyName = "Acacia.Engine";
    private const string AcaciaScriptFullName = "Acacia.Engine.AcaciaScript";
    private const string ManifestTypeFullName = "Acacia.Generated.EcsFieldManifest";
    private const string ManifestConstName = "Json";
    private const string GetBlobSpanMethodName = "GetScriptFieldBlobSpan";
    private const string WovenFieldsAttributeFullName = "Acacia.Engine.AcaciaWovenFieldsAttribute";

    /// <summary>
    /// ECS value type tags occupy 0..12; reference tags sit above: asset (17) and
    /// node/component world references (18). A value field is blob-backed with a
    /// direct unaligned read/write; a reference field is a 16-byte GUID slot that
    /// materializes its target through the typed reference helpers. Both are woven.
    /// </summary>
    private const byte MaxValueTypeTag = 12;
    private const byte AssetRefTypeTag = 17;
    private const byte WorldRefTypeTag = 18;

    /// <summary>
    /// Dynamic (variable-size) scalar-string tag. A string is not a fixed blob
    /// field: its authoritative storage is the entity's native
    /// <c>DynamicScriptFields</c>, keyed by field name, and its woven accessors go
    /// through the version-stamped string-field cache rather than the blob span.
    /// </summary>
    private const byte DynamicStringTypeTag = 13;

    /// <summary>A dynamic scalar field (kind 0): a single value, not a collection.</summary>
    private const int DynamicScalarKind = 0;

    /// <summary>
    /// A dynamic single-dimension array field (kind 1). Its elements live in the
    /// entity's native <c>DynamicScriptFields</c> payload; the weaver rewrites
    /// element loads/stores, length reads, and whole-array assignments into calls to
    /// per-field forwarders that go straight to native storage element-by-element.
    /// Dictionaries (kind 3) are not yet woven.
    /// </summary>
    private const int DynamicArrayKind = 1;

    /// <summary>
    /// A dynamic <c>List&lt;T&gt;</c> field (kind 2). It shares the array wire format
    /// but is variable-length: the weaver replaces the backing field with a live
    /// <c>AcaciaScriptList&lt;T&gt;</c> view over the entity's native
    /// <c>DynamicScriptFields</c> payload, rewriting each <c>ldfld</c> into a call to
    /// a per-field shim getter and redirecting the <c>List&lt;T&gt;</c> member calls,
    /// <c>foreach</c>, and whole-list assignments onto that view.
    /// </summary>
    private const int DynamicListKind = 2;

    /// <summary>
    /// The largest woven array element tag. An array element is woven when its
    /// dynamic element tag is a fixed unmanaged scalar (0..12, plus sbyte 14,
    /// ushort 15, char 16) or a string (13) — the same scalars a top-level dynamic
    /// string field or a value blob field is woven from. Reference-element arrays
    /// (tags 17/18) are not yet woven.
    /// </summary>
    private const byte MaxDynamicScalarTag = 16;

    /// <summary>
    /// The woven-fields attribute tag stamped for a dynamic array field. It is
    /// deliberately outside the fixed-blob tag range (0..12 values, 17/18 refs) and
    /// distinct from the dynamic-string tag (13), so the metadata readers skip it
    /// when summing fixed blob widths — an array carries no fixed blob slot.
    /// </summary>
    private const byte WovenArrayTableTag = 19;

    /// <summary>
    /// The woven-fields attribute tag stamped for a dynamic <c>List&lt;T&gt;</c>
    /// field. Like the array tag it sits outside the fixed-blob tag range and is
    /// distinct from the dynamic-string (13) and array (19) tags, so the metadata
    /// readers skip it when summing fixed blob widths — a list carries no fixed
    /// blob slot.
    /// </summary>
    private const byte WovenListTableTag = 20;

    private const string NodeFullName = "Acacia.Engine.Node";
    private const string ComponentFullName = "Acacia.Engine.Component";
    private const string AssetRefOpenTypeName = "Acacia.Engine.AssetRef`1";
    private const string StringFullName = "System.String";
    private const string ObjectFullName = "System.Object";
    private const string ScriptStringFieldCacheFullName = "Acacia.Engine.ScriptStringFieldCache";
    private const string AcaciaScriptListOpenTypeName = "Acacia.Engine.AcaciaScriptList`1";
    private const string ListOpenTypeFullName = "System.Collections.Generic.List`1";
    private const string ListEnumeratorFullName = "System.Collections.Generic.List`1/Enumerator";

    /// <summary>The blob-storage shape of a woven field, driving accessor emission.</summary>
    private enum FieldWeaveKind
    {
        /// <summary>Value tag 0..12: direct <c>Unsafe.ReadUnaligned/WriteUnaligned</c>.</summary>
        Value,

        /// <summary>Asset tag 17: <c>Read/WriteAssetRefField&lt;T&gt;</c>.</summary>
        AssetRef,

        /// <summary>Node world ref (tag 18): <c>ReadNodeRefField&lt;T&gt;</c> / <c>WriteNodeRefField</c>.</summary>
        NodeRef,

        /// <summary>Component world ref (tag 18): <c>ReadComponentRefField&lt;T&gt;</c> / <c>WriteComponentRefField</c>.</summary>
        ComponentRef,

        /// <summary>
        /// Dynamic scalar string (tag 13): native-storage-backed through
        /// <c>ReadStringField</c>/<c>WriteStringField</c> and a per-field
        /// version-stamped cache, with no fixed blob offset.
        /// </summary>
        StringDynamic,
    }

    /// <summary>
    /// How one woven array/list element is marshaled: a fixed-width value, a string,
    /// or one of the three reference kinds (each a 16-byte GUID element). The
    /// asset-vs-world split comes from the element tag (17 vs 18); the node-vs-
    /// component split (both tag 18) comes from the element type through Cecil, just
    /// as it does for a fixed reference field.
    /// </summary>
    private enum ElementMarshalKind
    {
        Value,
        String,
        AssetRef,
        NodeRef,
        ComponentRef,
    }

    /// <summary>
    /// Classify a collection element from its dynamic tag and compiled type. Value
    /// and string elements keep the existing scalar path; tags 17/18 are reference
    /// elements whose kind and generic argument are re-derived from the element type
    /// (the asset argument of an <c>AssetRef&lt;T&gt;</c>, or the Node/Component type
    /// itself), exactly like <see cref="ClassifyField"/> does for a fixed ref field.
    /// </summary>
    private static (ElementMarshalKind Kind, TypeReference RefTypeArg) ClassifyElement(
        byte elementTag, TypeReference elementType, FieldReference field)
    {
        if (elementTag == DynamicStringTypeTag)
        {
            return (ElementMarshalKind.String, elementType);
        }

        if (elementTag <= MaxDynamicScalarTag)
        {
            return (ElementMarshalKind.Value, elementType);
        }

        if (elementTag == AssetRefTypeTag)
        {
            if (elementType is not GenericInstanceType asset ||
                asset.ElementType.FullName != AssetRefOpenTypeName ||
                asset.GenericArguments.Count != 1)
            {
                throw new WeaverException(
                    $"field '{field.FullName}' has a collection element tagged as an asset reference " +
                    $"(tag {AssetRefTypeTag}) but its element type is '{elementType.FullName}', not an " +
                    "AssetRef<T>. The generated manifest and the compiled assembly are out of step; rebuild.");
            }

            return (ElementMarshalKind.AssetRef, asset.GenericArguments[0]);
        }

        if (elementTag == WorldRefTypeTag)
        {
            if (InheritsFrom(elementType, NodeFullName))
            {
                return (ElementMarshalKind.NodeRef, elementType);
            }

            if (InheritsFrom(elementType, ComponentFullName))
            {
                return (ElementMarshalKind.ComponentRef, elementType);
            }

            throw new WeaverException(
                $"field '{field.FullName}' has a collection element tagged as a world reference " +
                $"(tag {WorldRefTypeTag}) but its element type '{elementType.FullName}' is neither a Node " +
                "nor a Component. The generated manifest and the compiled assembly are out of step; rebuild.");
        }

        throw new WeaverException(
            $"field '{field.FullName}' carries unknown collection element tag {elementTag}; the source " +
            "generator and the weaver are out of step.");
    }

    public string Name => "tier1-field-weave";

    public bool Apply(WeaveContext context)
    {
        ModuleDefinition module = context.Module;

        string? manifestJson = ReadManifestJson(module);
        if (manifestJson is null)
        {
            // No generated ECS field manifest: the assembly carries no script with
            // fixed fields (or was never processed by the source generator). There
            // is nothing to weave.
            return false;
        }

        var manifestTypes = ParseManifest(manifestJson);
        if (manifestTypes.Count == 0)
        {
            return false;
        }

        var plan = BuildPlan(context, module, manifestTypes);
        var arrayPlan = BuildArrayPlan(context, module, manifestTypes);
        var listPlan = BuildListPlan(context, module, manifestTypes);
        if (plan.Count == 0 && arrayPlan.Count == 0 && listPlan.Count == 0)
        {
            return false;
        }

        var api = new WeaveApi(module);

        // Create the replacement properties and array forwarders before rewriting
        // call sites: the rewrite substitutes the accessor references produced here.
        // Capture the set of method bodies to rewrite up front so the freshly added
        // accessor/forwarder bodies (which contain no woven field access) are never
        // themselves scanned.
        var methodsToRewrite = module.GetTypes()
            .SelectMany(t => t.Methods)
            .Where(m => m.HasBody)
            .ToList();

        foreach (WovenField woven in plan.Values)
        {
            CreateProperty(module, api, woven);
        }

        foreach (WovenArrayField woven in arrayPlan.Values)
        {
            CreateArrayForwarders(module, api, woven);
        }

        foreach (WovenListField woven in listPlan.Values)
        {
            CreateListForwarders(module, api, woven);
        }

        // Rewrite array element/length/whole-array access first (it fuses the
        // ldfld+ldelem/stelem/ldlen pairs by stack simulation over the pristine
        // stream), then the List<T> live-view access (also stack-simulated), then the
        // scalar/reference/string field access. The three rewrites touch disjoint
        // fields, and each mutation preserves per-instruction net stack effects, so
        // their order does not affect the others' analysis.
        RewriteArrayFieldAccess(methodsToRewrite, arrayPlan);
        RewriteListFieldAccess(module, api, methodsToRewrite, listPlan);
        RewriteFieldAccess(methodsToRewrite, plan);

        // Remove the backing fields only after every call site was rewritten.
        foreach (WovenField woven in plan.Values)
        {
            woven.DeclaringType.Fields.Remove(woven.Field);
        }

        foreach (WovenArrayField woven in arrayPlan.Values)
        {
            woven.DeclaringType.Fields.Remove(woven.Field);
        }

        foreach (WovenListField woven in listPlan.Values)
        {
            woven.DeclaringType.Fields.Remove(woven.Field);
        }

        StampWovenFieldAttributes(
            module, api, WovenTableRecords(plan.Values, arrayPlan.Values, listPlan.Values));
        return true;
    }

    /// <summary>
    /// The flattened woven-fields metadata records for the scalar/reference/string
    /// fields, the dynamic array fields, and the dynamic list fields, stamped into
    /// the per-type <c>[AcaciaWovenFields]</c> table. An array or list carries no
    /// fixed blob slot, so it is recorded with offset/size 0 and its dynamic tag.
    /// </summary>
    private static IEnumerable<WovenTableRecord> WovenTableRecords(
        IEnumerable<WovenField> scalarFields,
        IEnumerable<WovenArrayField> arrayFields,
        IEnumerable<WovenListField> listFields)
    {
        foreach (WovenField woven in scalarFields)
        {
            yield return new WovenTableRecord(
                woven.DeclaringType, woven.Field.Name, woven.Offset, woven.Size, woven.Tag);
        }

        foreach (WovenArrayField woven in arrayFields)
        {
            yield return new WovenTableRecord(
                woven.DeclaringType, woven.Field.Name, 0, 0, WovenArrayTableTag);
        }

        foreach (WovenListField woven in listFields)
        {
            yield return new WovenTableRecord(
                woven.DeclaringType, woven.Field.Name, 0, 0, WovenListTableTag);
        }
    }

    // ------------------------------------------------------------------
    // Manifest
    // ------------------------------------------------------------------

    private static string? ReadManifestJson(ModuleDefinition module)
    {
        TypeDefinition? manifestType = module.GetType(ManifestTypeFullName);
        FieldDefinition? jsonField = manifestType?.Fields
            .FirstOrDefault(f => f.Name == ManifestConstName && f.IsLiteral);
        return jsonField?.Constant as string;
    }

    private static List<ManifestType> ParseManifest(string json)
    {
        using var document = JsonDocument.Parse(json);
        JsonElement root = document.RootElement;

        int schemaVersion = root.GetProperty("schemaVersion").GetInt32();
        if (schemaVersion != 1)
        {
            throw new WeaverException(
                $"unsupported ECS field manifest schema version {schemaVersion}; the weaver targets " +
                "schema version 1. The source generator and the weaver are out of step.");
        }

        var types = new List<ManifestType>();
        foreach (JsonElement typeElement in root.GetProperty("types").EnumerateArray())
        {
            string fullName = typeElement.GetProperty("fullName").GetString()
                ?? throw new WeaverException("ECS field manifest type is missing fullName.");

            var fixedFields = new List<ManifestField>();
            foreach (JsonElement fieldElement in typeElement.GetProperty("fixedFields").EnumerateArray())
            {
                fixedFields.Add(new ManifestField(
                    fieldElement.GetProperty("name").GetString()
                        ?? throw new WeaverException($"ECS fixed field in {fullName} is missing name."),
                    fieldElement.GetProperty("size").GetInt32(),
                    fieldElement.GetProperty("align").GetInt32(),
                    (byte)fieldElement.GetProperty("typeTag").GetInt32()));
            }

            // dynamicFields is additive: older manifests (and the synthesized
            // Tier-1/Tier-2 test fixtures) omit it entirely, so a missing key is a
            // type with no variable-size fields, not an error.
            var dynamicFields = new List<ManifestDynamicField>();
            if (typeElement.TryGetProperty("dynamicFields", out JsonElement dynamicArray))
            {
                foreach (JsonElement fieldElement in dynamicArray.EnumerateArray())
                {
                    // elementTag is additive alongside kind/valueTag: a manifest that
                    // predates array weaving omits it, which reads back as tag 0 and
                    // matters only for array/list kinds (a scalar ignores it).
                    byte elementTag = fieldElement.TryGetProperty("elementTag", out JsonElement elementTagElement)
                        ? (byte)elementTagElement.GetInt32()
                        : (byte)0;
                    dynamicFields.Add(new ManifestDynamicField(
                        fieldElement.GetProperty("name").GetString()
                            ?? throw new WeaverException($"ECS dynamic field in {fullName} is missing name."),
                        fieldElement.GetProperty("kind").GetInt32(),
                        (byte)fieldElement.GetProperty("valueTag").GetInt32(),
                        elementTag));
                }
            }

            types.Add(new ManifestType(fullName, fixedFields, dynamicFields));
        }

        return types;
    }

    /// <summary>
    /// Reproduces the FieldScanner's repr(C) layout over the manifest's fixed
    /// fields, byte-for-byte, so the woven offsets equal the authoritative ones.
    /// Returns the byte offset of each fixed field, parallel to
    /// <paramref name="fields"/>.
    /// </summary>
    private static int[] ComputeLayout(IReadOnlyList<ManifestField> fields)
    {
        var offsets = new int[fields.Count];
        int offset = 0;
        for (int i = 0; i < fields.Count; i++)
        {
            int align = fields[i].Align;
            int padding = (align - (offset % align)) % align;
            offset += padding;
            offsets[i] = offset;
            offset += fields[i].Size;
        }

        return offsets;
    }

    // ------------------------------------------------------------------
    // Plan
    // ------------------------------------------------------------------

    private static Dictionary<FieldDefinition, WovenField> BuildPlan(
        WeaveContext context, ModuleDefinition module, List<ManifestType> manifestTypes)
    {
        // In-module type lookup normalizing Cecil's nested-type '/' separator to
        // the '.' the generator's fully-qualified names use.
        var typesByName = new Dictionary<string, TypeDefinition>(System.StringComparer.Ordinal);
        foreach (TypeDefinition type in module.GetTypes())
        {
            typesByName[type.FullName.Replace('/', '.')] = type;
        }

        var plan = new Dictionary<FieldDefinition, WovenField>();
        foreach (ManifestType manifestType in manifestTypes)
        {
            if (!typesByName.TryGetValue(manifestType.FullName, out TypeDefinition? scriptType))
            {
                throw new WeaverException(
                    $"ECS field manifest names type '{manifestType.FullName}', but no such type is " +
                    $"defined in assembly '{module.Assembly.Name.Name}'. The generated manifest and the " +
                    "compiled assembly are out of step; rebuild.");
            }

            int[] offsets = ComputeLayout(manifestType.FixedFields);
            for (int i = 0; i < manifestType.FixedFields.Count; i++)
            {
                ManifestField field = manifestType.FixedFields[i];

                (TypeDefinition declaring, FieldDefinition definition)? located =
                    LocateField(scriptType, field.Name);
                if (located is null)
                {
                    throw new WeaverException(
                        $"ECS field manifest lists field '{field.Name}' on '{manifestType.FullName}', " +
                        "but no such instance field exists on the type or its base chain. The generated " +
                        "manifest and the compiled assembly are out of step; rebuild.");
                }

                (TypeDefinition declaring, FieldDefinition definition) = located.Value;

                if (declaring.Module != module)
                {
                    // The field is inherited from a base type in another assembly,
                    // which was woven when that assembly was built. Its blob offset
                    // there may differ from this derived type's layout (derived-first
                    // ordering), so re-weaving here is unsound. Cross-assembly
                    // inherited fields are a later stage; surface the gap and
                    // leave the inherited accessor to serve the base's offset.
                    context.Diagnostics.Add(
                        $"Acacia.Weaver : warning ACACIAWEAVE011 : script '{manifestType.FullName}' inherits " +
                        $"serialized field '{field.Name}' from '{declaring.FullName}' in another " +
                        "assembly; cross-assembly inherited field weaving is not yet supported, so this " +
                        "field's ECS-blob offset in the derived type is not re-woven.");
                    continue;
                }

                (FieldWeaveKind kind, TypeReference? refElement) = ClassifyField(field, definition);

                if (plan.TryGetValue(definition, out WovenField? existing))
                {
                    if (existing.Offset != offsets[i])
                    {
                        throw new WeaverException(
                            $"serialized field '{declaring.FullName}.{field.Name}' resolves to inconsistent " +
                            $"blob offsets ({existing.Offset} vs {offsets[i]}) across the concrete script types " +
                            "that inherit it. A single baked property offset cannot satisfy a base field " +
                            "whose subclasses reorder the blob; this inheritance shape is not supported.");
                    }

                    continue;
                }

                plan.Add(definition, new WovenField(
                    declaring, definition, offsets[i], field.Size, field.Tag, kind, refElement));
            }

            // Variable-size dynamic fields carry no repr(C) offset; a woven string
            // is stored by name in native DynamicScriptFields. Only scalar strings
            // are woven at this tier — arrays, lists, dictionaries and the other
            // dynamic scalars still sync through the managed path.
            foreach (ManifestDynamicField dynamicField in manifestType.DynamicFields)
            {
                if (dynamicField.Kind != DynamicScalarKind || dynamicField.ValueTag != DynamicStringTypeTag)
                {
                    continue;
                }

                (TypeDefinition declaring, FieldDefinition definition)? locatedString =
                    LocateField(scriptType, dynamicField.Name);
                if (locatedString is null)
                {
                    throw new WeaverException(
                        $"ECS field manifest lists dynamic string field '{dynamicField.Name}' on " +
                        $"'{manifestType.FullName}', but no such instance field exists on the type or its " +
                        "base chain. The generated manifest and the compiled assembly are out of step; rebuild.");
                }

                (TypeDefinition declaring, FieldDefinition definition) = locatedString.Value;

                if (definition.FieldType.FullName != StringFullName)
                {
                    throw new WeaverException(
                        $"field '{definition.FullName}' is tagged as a dynamic string (tag {DynamicStringTypeTag}) " +
                        $"but its type is '{definition.FieldType.FullName}', not System.String. The generated " +
                        "manifest and the compiled assembly are out of step; rebuild.");
                }

                if (declaring.Module != module)
                {
                    context.Diagnostics.Add(
                        $"Acacia.Weaver : warning ACACIAWEAVE011 : script '{manifestType.FullName}' inherits " +
                        $"serialized string field '{dynamicField.Name}' from '{declaring.FullName}' in another " +
                        "assembly; cross-assembly inherited field weaving is not yet supported, so this " +
                        "field is not re-woven.");
                    continue;
                }

                if (plan.ContainsKey(definition))
                {
                    continue;
                }

                plan.Add(definition, new WovenField(
                    declaring, definition, 0, 0, DynamicStringTypeTag, FieldWeaveKind.StringDynamic, null));
            }
        }

        return plan;
    }

    private static (TypeDefinition, FieldDefinition)? LocateField(TypeDefinition start, string name)
    {
        for (TypeDefinition? type = start; type is not null && type.FullName != AcaciaScriptFullName;)
        {
            FieldDefinition? field = type.Fields.FirstOrDefault(f => f.Name == name && !f.IsStatic);
            if (field is not null)
            {
                return (type, field);
            }

            type = type.BaseType?.Resolve();
        }

        return null;
    }

    // ------------------------------------------------------------------
    // Array plan
    // ------------------------------------------------------------------

    /// <summary>
    /// Collect the single-dimension array fields to weave (kind 1 with a woven
    /// scalar or string element tag). Each becomes native-storage-backed element
    /// accessors; the backing array field is removed and its element loads/stores,
    /// length reads, and whole-array assignments are rewritten to forwarders.
    /// </summary>
    private static Dictionary<FieldDefinition, WovenArrayField> BuildArrayPlan(
        WeaveContext context, ModuleDefinition module, List<ManifestType> manifestTypes)
    {
        var typesByName = new Dictionary<string, TypeDefinition>(System.StringComparer.Ordinal);
        foreach (TypeDefinition type in module.GetTypes())
        {
            typesByName[type.FullName.Replace('/', '.')] = type;
        }

        var plan = new Dictionary<FieldDefinition, WovenArrayField>();
        foreach (ManifestType manifestType in manifestTypes)
        {
            if (!typesByName.TryGetValue(manifestType.FullName, out TypeDefinition? scriptType))
            {
                // BuildPlan already validated every manifest type resolves; a value
                // weave (or none) may still list array-only dynamic fields here.
                continue;
            }

            foreach (ManifestDynamicField dynamicField in manifestType.DynamicFields)
            {
                if (dynamicField.Kind != DynamicArrayKind ||
                    (dynamicField.ElementTag > MaxDynamicScalarTag &&
                        dynamicField.ElementTag != AssetRefTypeTag &&
                        dynamicField.ElementTag != WorldRefTypeTag))
                {
                    // Not an array, or an array whose element tag is neither a woven
                    // scalar/string (0..16) nor a reference (17/18); leave it on the
                    // managed sync path.
                    continue;
                }

                (TypeDefinition declaring, FieldDefinition definition)? located =
                    LocateField(scriptType, dynamicField.Name);
                if (located is null)
                {
                    throw new WeaverException(
                        $"ECS field manifest lists dynamic array field '{dynamicField.Name}' on " +
                        $"'{manifestType.FullName}', but no such instance field exists on the type or its " +
                        "base chain. The generated manifest and the compiled assembly are out of step; rebuild.");
                }

                (TypeDefinition declaring, FieldDefinition definition) = located.Value;

                if (definition.FieldType is not ArrayType arrayType || arrayType.Rank != 1)
                {
                    throw new WeaverException(
                        $"field '{definition.FullName}' is tagged as a dynamic array (kind {DynamicArrayKind}) " +
                        $"but its type is '{definition.FieldType.FullName}', not a single-dimension array. The " +
                        "generated manifest and the compiled assembly are out of step; rebuild.");
                }

                if (declaring.Module != module)
                {
                    context.Diagnostics.Add(
                        $"Acacia.Weaver : warning ACACIAWEAVE011 : script '{manifestType.FullName}' inherits " +
                        $"serialized array field '{dynamicField.Name}' from '{declaring.FullName}' in another " +
                        "assembly; cross-assembly inherited field weaving is not yet supported, so this " +
                        "field is not re-woven.");
                    continue;
                }

                if (plan.ContainsKey(definition))
                {
                    continue;
                }

                TypeReference elementType = module.ImportReference(arrayType.ElementType);
                (ElementMarshalKind elementKind, TypeReference refTypeArg) =
                    ClassifyElement(dynamicField.ElementTag, elementType, definition);
                plan.Add(definition, new WovenArrayField(
                    declaring,
                    definition,
                    dynamicField.ElementTag,
                    elementType,
                    elementKind,
                    module.ImportReference(refTypeArg)));
            }
        }

        return plan;
    }

    // ------------------------------------------------------------------
    // List plan
    // ------------------------------------------------------------------

    /// <summary>
    /// Collect the <c>List&lt;T&gt;</c> fields to weave (kind 2 with a woven scalar or
    /// string element tag). Each becomes a live <c>AcaciaScriptList&lt;T&gt;</c> view
    /// over native storage; the backing list field is removed and its member calls,
    /// <c>foreach</c>, and whole-list assignments are rewritten onto the view.
    /// </summary>
    private static Dictionary<FieldDefinition, WovenListField> BuildListPlan(
        WeaveContext context, ModuleDefinition module, List<ManifestType> manifestTypes)
    {
        var typesByName = new Dictionary<string, TypeDefinition>(System.StringComparer.Ordinal);
        foreach (TypeDefinition type in module.GetTypes())
        {
            typesByName[type.FullName.Replace('/', '.')] = type;
        }

        var plan = new Dictionary<FieldDefinition, WovenListField>();
        foreach (ManifestType manifestType in manifestTypes)
        {
            if (!typesByName.TryGetValue(manifestType.FullName, out TypeDefinition? scriptType))
            {
                continue;
            }

            foreach (ManifestDynamicField dynamicField in manifestType.DynamicFields)
            {
                if (dynamicField.Kind != DynamicListKind ||
                    (dynamicField.ElementTag > MaxDynamicScalarTag &&
                        dynamicField.ElementTag != AssetRefTypeTag &&
                        dynamicField.ElementTag != WorldRefTypeTag))
                {
                    // Not a list, or a list whose element tag is neither a woven
                    // scalar/string (0..16) nor a reference (17/18); leave it on the
                    // managed sync path.
                    continue;
                }

                (TypeDefinition declaring, FieldDefinition definition)? located =
                    LocateField(scriptType, dynamicField.Name);
                if (located is null)
                {
                    throw new WeaverException(
                        $"ECS field manifest lists dynamic list field '{dynamicField.Name}' on " +
                        $"'{manifestType.FullName}', but no such instance field exists on the type or its " +
                        "base chain. The generated manifest and the compiled assembly are out of step; rebuild.");
                }

                (TypeDefinition declaring, FieldDefinition definition) = located.Value;

                if (definition.FieldType is not GenericInstanceType listType ||
                    listType.ElementType.FullName != ListOpenTypeFullName ||
                    listType.GenericArguments.Count != 1)
                {
                    throw new WeaverException(
                        $"field '{definition.FullName}' is tagged as a dynamic list (kind {DynamicListKind}) " +
                        $"but its type is '{definition.FieldType.FullName}', not a List<T>. The generated " +
                        "manifest and the compiled assembly are out of step; rebuild.");
                }

                if (declaring.Module != module)
                {
                    context.Diagnostics.Add(
                        $"Acacia.Weaver : warning ACACIAWEAVE011 : script '{manifestType.FullName}' inherits " +
                        $"serialized list field '{dynamicField.Name}' from '{declaring.FullName}' in another " +
                        "assembly; cross-assembly inherited field weaving is not yet supported, so this " +
                        "field is not re-woven.");
                    continue;
                }

                if (plan.ContainsKey(definition))
                {
                    continue;
                }

                TypeReference elementType = module.ImportReference(listType.GenericArguments[0]);
                (ElementMarshalKind elementKind, TypeReference _) =
                    ClassifyElement(dynamicField.ElementTag, elementType, definition);
                plan.Add(definition, new WovenListField(
                    declaring,
                    definition,
                    dynamicField.ElementTag,
                    elementType,
                    elementKind));
            }
        }

        return plan;
    }

    /// <summary>
    /// Map a manifest fixed field to its blob-storage kind, cross-checking the
    /// generator's type tag against the compiled field type. The asset-vs-world
    /// split comes from the tag (17 vs 18); the node-vs-component split (both tag
    /// 18) and every generic argument come from Cecil, since the manifest does not
    /// record it. A tag/type disagreement is a loud generator/assembly skew.
    /// </summary>
    private static (FieldWeaveKind, TypeReference?) ClassifyField(ManifestField field, FieldDefinition definition)
    {
        if (field.Tag <= MaxValueTypeTag)
        {
            return (FieldWeaveKind.Value, null);
        }

        if (field.Tag == AssetRefTypeTag)
        {
            if (definition.FieldType is not GenericInstanceType asset ||
                asset.ElementType.FullName != AssetRefOpenTypeName ||
                asset.GenericArguments.Count != 1)
            {
                throw new WeaverException(
                    $"field '{definition.FullName}' is tagged as an asset reference (tag {AssetRefTypeTag}) " +
                    $"but its type is '{definition.FieldType.FullName}', not an AssetRef<T>. The generated " +
                    "manifest and the compiled assembly are out of step; rebuild.");
            }

            return (FieldWeaveKind.AssetRef, asset.GenericArguments[0]);
        }

        if (field.Tag == WorldRefTypeTag)
        {
            if (InheritsFrom(definition.FieldType, NodeFullName))
            {
                return (FieldWeaveKind.NodeRef, definition.FieldType);
            }

            if (InheritsFrom(definition.FieldType, ComponentFullName))
            {
                return (FieldWeaveKind.ComponentRef, definition.FieldType);
            }

            throw new WeaverException(
                $"field '{definition.FullName}' is tagged as a world reference (tag {WorldRefTypeTag}) but its " +
                $"type '{definition.FieldType.FullName}' is neither a Node nor a Component. The generated " +
                "manifest and the compiled assembly are out of step; rebuild.");
        }

        throw new WeaverException(
            $"field '{definition.FullName}' carries unknown ECS type tag {field.Tag}; the source generator " +
            "and the weaver are out of step.");
    }

    /// <summary>
    /// True when <paramref name="type"/> is, or derives from, the type named
    /// <paramref name="baseFullName"/>. Node subtypes (Node2D/Node3D) and every
    /// Component subclass resolve through their base chain.
    /// </summary>
    private static bool InheritsFrom(TypeReference type, string baseFullName)
    {
        for (TypeDefinition? current = type.Resolve(); current is not null; current = current.BaseType?.Resolve())
        {
            if (current.FullName == baseFullName)
            {
                return true;
            }
        }

        return false;
    }

    // ------------------------------------------------------------------
    // Property synthesis
    // ------------------------------------------------------------------

    private static void CreateProperty(ModuleDefinition module, WeaveApi api, WovenField woven)
    {
        FieldDefinition field = woven.Field;
        TypeReference fieldType = field.FieldType;
        MethodAttributes visibility = AccessorVisibility(field);

        if (woven.Kind == FieldWeaveKind.StringDynamic)
        {
            // The per-instance read cache backing the woven string. An unspeakable
            // angle-bracket name never collides with a user identifier, and the
            // field is added after the rewrite set was captured, so its accessor
            // ldflda is never scanned and it is not itself a weave target.
            var cacheField = new FieldDefinition(
                $"<{field.Name}>k__ScriptStringFieldCache",
                FieldAttributes.Private,
                api.ScriptStringFieldCache);
            woven.DeclaringType.Fields.Add(cacheField);
            woven.CacheField = cacheField;
        }

        var getter = new MethodDefinition(
            "get_" + field.Name,
            visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
            fieldType);
        EmitGetterBody(module, api, getter, woven);
        woven.DeclaringType.Methods.Add(getter);

        var setter = new MethodDefinition(
            "set_" + field.Name,
            visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        setter.Parameters.Add(new ParameterDefinition("value", ParameterAttributes.None, fieldType));
        EmitSetterBody(module, api, setter, woven);
        woven.DeclaringType.Methods.Add(setter);

        var property = new PropertyDefinition(field.Name, PropertyAttributes.None, fieldType)
        {
            GetMethod = getter,
            SetMethod = setter,
        };

        // Preserve the field's tooling attributes (SerializeField, Range, Tooltip,
        // Header, ...) by moving them onto the property so reflection-based tooling
        // still sees them on the same-named member.
        foreach (CustomAttribute attribute in field.CustomAttributes)
        {
            property.CustomAttributes.Add(attribute);
        }

        woven.DeclaringType.Properties.Add(property);
        woven.Getter = getter;
        woven.Setter = setter;
    }

    private static void EmitGetterBody(ModuleDefinition module, WeaveApi api, MethodDefinition getter, WovenField woven)
    {
        ILProcessor il = getter.Body.GetILProcessor();

        if (woven.Kind == FieldWeaveKind.StringDynamic)
        {
            // return this.ReadStringField(ref this.<cache>, "Name");
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldflda, woven.CacheField);
            il.Emit(OpCodes.Ldstr, woven.Field.Name);
            il.Emit(OpCodes.Call, api.ReadStringField);
            il.Emit(OpCodes.Ret);
            return;
        }

        if (woven.Kind != FieldWeaveKind.Value)
        {
            // Reference read: `return this.Read*RefField<T>(offset);`. The helper
            // reads the 16-byte GUID slot and materializes the live target.
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldc_I4, woven.Offset);
            il.Emit(OpCodes.Call, ReferenceReadMethod(module, api, woven));
            il.Emit(OpCodes.Ret);
            return;
        }

        var span = new VariableDefinition(api.SpanByte);
        getter.Body.Variables.Add(span);
        getter.Body.InitLocals = true;

        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Call, api.GetBlobSpan);
        il.Emit(OpCodes.Stloc, span);
        il.Emit(OpCodes.Ldloca, span);
        il.Emit(OpCodes.Ldc_I4, woven.Offset);
        il.Emit(OpCodes.Call, api.SpanByteGetItem);

        var read = new GenericInstanceMethod(api.ReadUnaligned);
        read.GenericArguments.Add(module.ImportReference(woven.Field.FieldType));
        il.Emit(OpCodes.Call, read);
        il.Emit(OpCodes.Ret);
    }

    private static void EmitSetterBody(ModuleDefinition module, WeaveApi api, MethodDefinition setter, WovenField woven)
    {
        ILProcessor il = setter.Body.GetILProcessor();

        if (woven.Kind == FieldWeaveKind.StringDynamic)
        {
            // this.WriteStringField(ref this.<cache>, "Name", value);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldflda, woven.CacheField);
            il.Emit(OpCodes.Ldstr, woven.Field.Name);
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Call, api.WriteStringField);
            il.Emit(OpCodes.Ret);
            return;
        }

        if (woven.Kind != FieldWeaveKind.Value)
        {
            // Reference write: `this.Write*RefField(offset, value);`. The node and
            // component helpers take the base Node/Component (an implicit upcast of
            // the more-derived field type); the asset helper is generic.
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldc_I4, woven.Offset);
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Call, ReferenceWriteMethod(module, api, woven));
            il.Emit(OpCodes.Ret);
            return;
        }

        var span = new VariableDefinition(api.SpanByte);
        setter.Body.Variables.Add(span);
        setter.Body.InitLocals = true;

        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Call, api.GetBlobSpan);
        il.Emit(OpCodes.Stloc, span);
        il.Emit(OpCodes.Ldloca, span);
        il.Emit(OpCodes.Ldc_I4, woven.Offset);
        il.Emit(OpCodes.Call, api.SpanByteGetItem);
        il.Emit(OpCodes.Ldarg_1);

        var write = new GenericInstanceMethod(api.WriteUnaligned);
        write.GenericArguments.Add(module.ImportReference(woven.Field.FieldType));
        il.Emit(OpCodes.Call, write);
        il.Emit(OpCodes.Ret);
    }

    /// <summary>
    /// The reference-read accessor for a woven ref field. Asset, node, and
    /// component reads are generic (instantiated with the asset type or the field
    /// type); the instantiation's return type is exactly the property type.
    /// </summary>
    private static MethodReference ReferenceReadMethod(ModuleDefinition module, WeaveApi api, WovenField woven)
    {
        MethodReference open = woven.Kind switch
        {
            FieldWeaveKind.AssetRef => api.ReadAssetRefField,
            FieldWeaveKind.NodeRef => api.ReadNodeRefField,
            FieldWeaveKind.ComponentRef => api.ReadComponentRefField,
            _ => throw new WeaverException($"non-reference field routed to reference read: {woven.Field.FullName}"),
        };

        var generic = new GenericInstanceMethod(open);
        generic.GenericArguments.Add(module.ImportReference(woven.ReferenceElement));
        return generic;
    }

    /// <summary>
    /// The reference-write accessor for a woven ref field. The asset write is
    /// generic (its parameter is <c>AssetRef&lt;T&gt;</c>); the node and component
    /// writes are non-generic and take the base <c>Node</c>/<c>Component</c>.
    /// </summary>
    private static MethodReference ReferenceWriteMethod(ModuleDefinition module, WeaveApi api, WovenField woven)
    {
        switch (woven.Kind)
        {
            case FieldWeaveKind.AssetRef:
                var generic = new GenericInstanceMethod(api.WriteAssetRefField);
                generic.GenericArguments.Add(module.ImportReference(woven.ReferenceElement));
                return generic;
            case FieldWeaveKind.NodeRef:
                return api.WriteNodeRefField;
            case FieldWeaveKind.ComponentRef:
                return api.WriteComponentRefField;
            default:
                throw new WeaverException($"non-reference field routed to reference write: {woven.Field.FullName}");
        }
    }

    private static MethodAttributes AccessorVisibility(FieldDefinition field)
    {
        if (field.IsPublic)
        {
            return MethodAttributes.Public;
        }

        if (field.IsFamily)
        {
            return MethodAttributes.Family;
        }

        if (field.IsFamilyOrAssembly)
        {
            return MethodAttributes.FamORAssem;
        }

        if (field.IsFamilyAndAssembly)
        {
            return MethodAttributes.FamANDAssem;
        }

        if (field.IsAssembly)
        {
            return MethodAttributes.Assembly;
        }

        return MethodAttributes.Private;
    }

    // ------------------------------------------------------------------
    // Array forwarder synthesis
    // ------------------------------------------------------------------

    /// <summary>
    /// Synthesize the four per-field forwarders a woven array field's rewritten
    /// call sites target — element get, element set, length, and whole-array
    /// assignment — each an instance method with the field's visibility whose body
    /// calls the matching <c>AcaciaScript</c> array helper. The rewrite fuses
    /// <c>ldfld arr; …; ldelem</c> into <c>this.&lt;arr&gt;k__ArrayGet(index)</c>
    /// and so on, keeping the object reference the <c>ldfld</c> would have consumed
    /// as the forwarder-call receiver, so cross-instance access stays correct.
    /// </summary>
    private static void CreateArrayForwarders(ModuleDefinition module, WeaveApi api, WovenArrayField woven)
    {
        FieldDefinition field = woven.Field;
        MethodAttributes visibility = AccessorVisibility(field);
        TypeReference elementType = woven.ElementType;
        TypeReference arrayType = field.FieldType;

        var getter = new MethodDefinition(
            $"<{field.Name}>k__ArrayGet",
            visibility | MethodAttributes.HideBySig,
            elementType);
        getter.Parameters.Add(new ParameterDefinition("index", ParameterAttributes.None, module.TypeSystem.Int32));
        EmitArrayGetterBody(module, api, getter, woven);
        woven.DeclaringType.Methods.Add(getter);
        woven.Getter = getter;

        var setter = new MethodDefinition(
            $"<{field.Name}>k__ArraySet",
            visibility | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        setter.Parameters.Add(new ParameterDefinition("index", ParameterAttributes.None, module.TypeSystem.Int32));
        setter.Parameters.Add(new ParameterDefinition("value", ParameterAttributes.None, elementType));
        EmitArraySetterBody(module, api, setter, woven);
        woven.DeclaringType.Methods.Add(setter);
        woven.Setter = setter;

        var length = new MethodDefinition(
            $"<{field.Name}>k__ArrayLen",
            visibility | MethodAttributes.HideBySig,
            module.TypeSystem.Int32);
        EmitArrayLengthBody(module, api, length, woven);
        woven.DeclaringType.Methods.Add(length);
        woven.Length = length;

        var setAll = new MethodDefinition(
            $"<{field.Name}>k__ArraySetAll",
            visibility | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        setAll.Parameters.Add(new ParameterDefinition("value", ParameterAttributes.None, arrayType));
        EmitArraySetAllBody(module, api, setAll, woven);
        woven.DeclaringType.Methods.Add(setAll);
        woven.SetAll = setAll;
    }

    private static void EmitArrayGetterBody(ModuleDefinition module, WeaveApi api, MethodDefinition getter, WovenArrayField woven)
    {
        ILProcessor il = getter.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldstr, woven.Field.Name);
        il.Emit(OpCodes.Ldarg_1);
        switch (woven.ElementKind)
        {
            case ElementMarshalKind.String:
                il.Emit(OpCodes.Call, api.ReadArrayElementString);
                break;
            case ElementMarshalKind.AssetRef:
                il.Emit(OpCodes.Call, GenericMethodOver(api.ReadArrayElementAssetRef, woven.RefTypeArg));
                break;
            case ElementMarshalKind.NodeRef:
                il.Emit(OpCodes.Call, GenericMethodOver(api.ReadArrayElementNode, woven.RefTypeArg));
                break;
            case ElementMarshalKind.ComponentRef:
                il.Emit(OpCodes.Call, GenericMethodOver(api.ReadArrayElementComponent, woven.RefTypeArg));
                break;
            default:
                il.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
                il.Emit(OpCodes.Call, GenericArrayHelper(module, api.ReadArrayElementValue, woven));
                break;
        }

        il.Emit(OpCodes.Ret);
    }

    private static void EmitArraySetterBody(ModuleDefinition module, WeaveApi api, MethodDefinition setter, WovenArrayField woven)
    {
        ILProcessor il = setter.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldstr, woven.Field.Name);
        il.Emit(OpCodes.Ldarg_1);
        switch (woven.ElementKind)
        {
            case ElementMarshalKind.String:
                il.Emit(OpCodes.Ldarg_2);
                il.Emit(OpCodes.Call, api.WriteArrayElementString);
                break;
            case ElementMarshalKind.AssetRef:
                il.Emit(OpCodes.Ldarg_2);
                il.Emit(OpCodes.Call, GenericMethodOver(api.WriteArrayElementAssetRef, woven.RefTypeArg));
                break;
            case ElementMarshalKind.NodeRef:
                il.Emit(OpCodes.Ldarg_2);
                il.Emit(OpCodes.Call, api.WriteArrayElementNodeRef);
                break;
            case ElementMarshalKind.ComponentRef:
                il.Emit(OpCodes.Ldarg_2);
                il.Emit(OpCodes.Call, api.WriteArrayElementComponentRef);
                break;
            default:
                il.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
                il.Emit(OpCodes.Ldarg_2);
                il.Emit(OpCodes.Call, GenericArrayHelper(module, api.WriteArrayElementValue, woven));
                break;
        }

        il.Emit(OpCodes.Ret);
    }

    private static void EmitArrayLengthBody(ModuleDefinition module, WeaveApi api, MethodDefinition length, WovenArrayField woven)
    {
        ILProcessor il = length.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldstr, woven.Field.Name);
        il.Emit(OpCodes.Call, api.ReadArrayLength);
        il.Emit(OpCodes.Ret);
    }

    private static void EmitArraySetAllBody(ModuleDefinition module, WeaveApi api, MethodDefinition setAll, WovenArrayField woven)
    {
        ILProcessor il = setAll.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldstr, woven.Field.Name);
        switch (woven.ElementKind)
        {
            case ElementMarshalKind.String:
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, api.WriteArrayStringValue);
                break;
            case ElementMarshalKind.AssetRef:
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, GenericMethodOver(api.WriteArrayAssetRefValue, woven.RefTypeArg));
                break;
            case ElementMarshalKind.NodeRef:
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, api.WriteArrayNodeRefValue);
                break;
            case ElementMarshalKind.ComponentRef:
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, api.WriteArrayComponentRefValue);
                break;
            default:
                il.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, GenericArrayHelper(module, api.WriteArrayValue, woven));
                break;
        }

        il.Emit(OpCodes.Ret);
    }

    /// <summary>
    /// Instantiate an open generic array helper (<c>ReadArrayElementValue&lt;T&gt;</c>
    /// and friends) at the field's element type.
    /// </summary>
    private static MethodReference GenericArrayHelper(ModuleDefinition module, MethodReference open, WovenArrayField woven)
        => GenericMethodOver(open, woven.ElementType);

    /// <summary>Instantiate an open generic method at a single explicit type argument.</summary>
    private static MethodReference GenericMethodOver(MethodReference open, TypeReference typeArg)
    {
        var generic = new GenericInstanceMethod(open);
        generic.GenericArguments.Add(typeArg);
        return generic;
    }

    // ------------------------------------------------------------------
    // List shim-getter + set-all synthesis
    // ------------------------------------------------------------------

    /// <summary>
    /// Synthesize the per-field members a woven <c>List&lt;T&gt;</c>'s rewritten call
    /// sites target: a lazily-bound cache field holding the live
    /// <c>AcaciaScriptList&lt;T&gt;</c> view, a shim getter each rewritten
    /// <c>ldfld</c> becomes a call to, and a whole-list set-all forwarder for
    /// <c>field = new List&lt;T&gt;{ ... }</c>/<c>field = null</c>. The getter caches
    /// the view on the instance so a hot loop that reads the field repeatedly does
    /// not allocate a fresh shim each time; a fresh managed instance (hot reload,
    /// clone) starts with a null cache and re-binds.
    /// </summary>
    private static void CreateListForwarders(ModuleDefinition module, WeaveApi api, WovenListField woven)
    {
        FieldDefinition field = woven.Field;
        MethodAttributes visibility = AccessorVisibility(field);
        GenericInstanceType shimType = MakeClosedType(module, api.AcaciaScriptListDef, woven.ElementType);

        var cache = new FieldDefinition(
            $"<{field.Name}>k__ListShimCache", FieldAttributes.Private, shimType);
        woven.DeclaringType.Fields.Add(cache);
        woven.ShimCache = cache;

        var getter = new MethodDefinition(
            $"<{field.Name}>k__ListShim",
            visibility | MethodAttributes.HideBySig,
            shimType);
        EmitListShimGetterBody(module, api, getter, woven, cache);
        woven.DeclaringType.Methods.Add(getter);
        woven.ShimGetter = getter;

        var setAll = new MethodDefinition(
            $"<{field.Name}>k__ListSetAll",
            visibility | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        setAll.Parameters.Add(new ParameterDefinition("value", ParameterAttributes.None, field.FieldType));
        EmitListSetAllBody(module, api, setAll, woven);
        woven.DeclaringType.Methods.Add(setAll);
        woven.SetAll = setAll;
    }

    private static void EmitListShimGetterBody(
        ModuleDefinition module, WeaveApi api, MethodDefinition getter, WovenListField woven, FieldDefinition cache)
    {
        // A value/string shim binds through CreateListShim<T>(name, tag, isString); a
        // reference shim binds through the matching ref factory (which bakes the tag
        // and the resolve/extract marshaling), taking only (name):
        //   if (this.<cache> is null) this.<cache> = this.Create*ListShim<T>(name[, tag, isString]);
        //   return this.<cache>;
        bool isRef = woven.ElementKind is
            ElementMarshalKind.AssetRef or ElementMarshalKind.NodeRef or ElementMarshalKind.ComponentRef;
        MethodReference open = woven.ElementKind switch
        {
            ElementMarshalKind.AssetRef => api.CreateAssetRefListShim,
            ElementMarshalKind.NodeRef => api.CreateNodeRefListShim,
            ElementMarshalKind.ComponentRef => api.CreateComponentRefListShim,
            _ => api.CreateListShim,
        };
        MethodReference create = GenericMethodOver(open, woven.ElementType);

        ILProcessor il = getter.Body.GetILProcessor();
        var reload = Instruction.Create(OpCodes.Ldarg_0);
        il.Append(Instruction.Create(OpCodes.Ldarg_0));
        il.Append(Instruction.Create(OpCodes.Ldfld, cache));
        il.Append(Instruction.Create(OpCodes.Brtrue_S, reload));
        il.Append(Instruction.Create(OpCodes.Ldarg_0));   // stfld target
        il.Append(Instruction.Create(OpCodes.Ldarg_0));   // factory receiver
        il.Append(Instruction.Create(OpCodes.Ldstr, woven.Field.Name));
        if (!isRef)
        {
            il.Append(Instruction.Create(OpCodes.Ldc_I4, (int)woven.ElementTag));
            il.Append(Instruction.Create(OpCodes.Ldc_I4, woven.IsStringElement ? 1 : 0));
        }

        il.Append(Instruction.Create(OpCodes.Call, create));
        il.Append(Instruction.Create(OpCodes.Stfld, cache));
        il.Append(reload);
        il.Append(Instruction.Create(OpCodes.Ldfld, cache));
        il.Append(Instruction.Create(OpCodes.Ret));
    }

    private static void EmitListSetAllBody(
        ModuleDefinition module, WeaveApi api, MethodDefinition setAll, WovenListField woven)
    {
        ILProcessor il = setAll.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldstr, woven.Field.Name);
        switch (woven.ElementKind)
        {
            case ElementMarshalKind.String:
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, api.WriteWholeListStrings);
                break;
            case ElementMarshalKind.AssetRef:
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, GenericMethodOver(api.WriteWholeListAssetRefs, woven.ElementType));
                break;
            case ElementMarshalKind.NodeRef:
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, GenericMethodOver(api.WriteWholeListNodeRefs, woven.ElementType));
                break;
            case ElementMarshalKind.ComponentRef:
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, GenericMethodOver(api.WriteWholeListComponentRefs, woven.ElementType));
                break;
            default:
                il.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, GenericMethodOver(api.WriteWholeListValue, woven.ElementType));
                break;
        }

        il.Emit(OpCodes.Ret);
    }

    /// <summary>
    /// A <see cref="MethodReference"/> to a member of a generic type instantiated at
    /// <paramref name="elementType"/> — the shim's <c>AcaciaScriptList&lt;T&gt;</c>
    /// and nested <c>Enumerator</c> members. The member's return/parameter types keep
    /// the open type's generic parameters, which Cecil resolves against the closed
    /// declaring type when the reference is written.
    /// </summary>
    private static MethodReference MakeMemberRef(
        ModuleDefinition module, MethodDefinition memberDefinition, TypeReference elementType)
    {
        MethodReference imported = module.ImportReference(memberDefinition);
        var closed = new GenericInstanceType(imported.DeclaringType);
        closed.GenericArguments.Add(elementType);

        var reference = new MethodReference(imported.Name, imported.ReturnType, closed)
        {
            HasThis = imported.HasThis,
            ExplicitThis = imported.ExplicitThis,
            CallingConvention = imported.CallingConvention,
        };
        foreach (ParameterDefinition parameter in imported.Parameters)
        {
            reference.Parameters.Add(new ParameterDefinition(parameter.ParameterType));
        }

        foreach (GenericParameter generic in imported.GenericParameters)
        {
            reference.GenericParameters.Add(new GenericParameter(generic.Name, reference));
        }

        return reference;
    }

    /// <summary>A closed <c>GenericInstanceType</c> of a generic type at one element type.</summary>
    private static GenericInstanceType MakeClosedType(
        ModuleDefinition module, TypeDefinition typeDefinition, TypeReference elementType)
    {
        var closed = new GenericInstanceType(module.ImportReference(typeDefinition));
        closed.GenericArguments.Add(elementType);
        return closed;
    }

    // ------------------------------------------------------------------
    // Call-site rewrite
    // ------------------------------------------------------------------

    private static void RewriteFieldAccess(
        List<MethodDefinition> methods, Dictionary<FieldDefinition, WovenField> plan)
    {
        var ldfldaSites = new List<string>();

        foreach (MethodDefinition method in methods)
        {
            bool isConstructor = method.IsConstructor && !method.IsStatic;
            ILProcessor il = method.Body.GetILProcessor();

            // Snapshot: constructor stores insert an extra instruction, mutating
            // the live collection while we walk it.
            foreach (Instruction instruction in method.Body.Instructions.ToArray())
            {
                if (instruction.Operand is not FieldReference fieldReference)
                {
                    continue;
                }

                FieldDefinition? definition = fieldReference.Resolve();
                if (definition is null || !plan.TryGetValue(definition, out WovenField? woven))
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
                    if (isConstructor)
                    {
                        // A field initializer is a serialized default, not a blob
                        // write: the blob is not attached during construction. Drop
                        // the store, discarding the value then the target reference,
                        // and keep any side effects the operand expressions had.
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
                    ldfldaSites.Add(
                        $"  {woven.DeclaringType.FullName}.{woven.Field.Name} taken by address in " +
                        $"{method.FullName} at IL_{instruction.Offset:x4}");
                }
            }
        }

        if (ldfldaSites.Count > 0)
        {
            throw new WeaverException(
                "a woven serialized field is taken by managed address (ldflda), which the read-" +
                "modify-writeback rewrite of a later stage handles; this stage cannot weave it soundly. " +
                "Refactor the site to read the whole value, mutate a local, and assign the property back:\n" +
                string.Join("\n", ldfldaSites));
        }
    }

    // ------------------------------------------------------------------
    // Array call-site rewrite (element/length fusion + whole-array assign)
    // ------------------------------------------------------------------

    private enum ArrayAccess
    {
        Get,
        Set,
        Length,
    }

    /// <summary>
    /// Rewrite every woven array field's element loads/stores, length reads, and
    /// whole-array assignments to the per-field forwarders. Element and length
    /// access is a fused pair — a <c>ldfld arr</c> that pushes the array reference
    /// and a later <c>ldelem</c>/<c>stelem</c>/<c>ldlen</c> that consumes it — found
    /// by simulating the stack forward from the <c>ldfld</c> to the instruction that
    /// pops the array slot. The <c>ldfld</c> becomes a <c>nop</c> (leaving its object
    /// reference as the forwarder-call receiver) and the consumer becomes the
    /// forwarder call, so nested and cross-instance accesses stay correct. A
    /// whole-array <c>stfld</c> becomes the set-all forwarder (or is dropped in a
    /// constructor, like a scalar field initializer). Any other shape — the array
    /// escaping whole, an element taken by address (<c>ldelema</c>), or the
    /// reference living across control flow — is a loud, actionable error naming the
    /// type, field, method, and IL offset, mirroring the scalar <c>ldflda</c> policy.
    /// </summary>
    private static void RewriteArrayFieldAccess(
        List<MethodDefinition> methods, Dictionary<FieldDefinition, WovenArrayField> arrayPlan)
    {
        if (arrayPlan.Count == 0)
        {
            return;
        }

        var escapes = new List<string>();

        foreach (MethodDefinition method in methods)
        {
            bool isConstructor = method.IsConstructor && !method.IsStatic;
            ILProcessor il = method.Body.GetILProcessor();
            HashSet<Instruction> branchTargets = CollectBranchTargets(method);

            var fusions = new List<(Instruction Ldfld, Instruction Consumer, MethodReference Target)>();
            var setAlls = new List<(Instruction Stfld, MethodReference Target)>();
            var ctorDrops = new List<Instruction>();

            foreach (Instruction instruction in method.Body.Instructions.ToArray())
            {
                if (instruction.Operand is not FieldReference fieldReference)
                {
                    continue;
                }

                FieldDefinition? definition = fieldReference.Resolve();
                if (definition is null || !arrayPlan.TryGetValue(definition, out WovenArrayField? woven))
                {
                    continue;
                }

                if (instruction.OpCode == OpCodes.Ldfld)
                {
                    (Instruction? consumer, ArrayAccess access) =
                        FindArrayConsumer(method, instruction, branchTargets, escapes, woven);
                    if (consumer is not null)
                    {
                        MethodReference target = access switch
                        {
                            ArrayAccess.Get => woven.Getter,
                            ArrayAccess.Set => woven.Setter,
                            _ => woven.Length,
                        };
                        fusions.Add((instruction, consumer, target));
                    }
                }
                else if (instruction.OpCode == OpCodes.Stfld)
                {
                    if (isConstructor)
                    {
                        ctorDrops.Add(instruction);
                    }
                    else
                    {
                        setAlls.Add((instruction, woven.SetAll));
                    }
                }
                else if (instruction.OpCode == OpCodes.Ldflda)
                {
                    escapes.Add(EscapeMessage(
                        woven, method, instruction, "the array field is taken by managed address (ldflda)"));
                }
            }

            // Apply after collecting: the in-place opcode swaps do not disturb the
            // instruction stream the simulation ran over; only the constructor drop
            // inserts (a trailing Pop), which is safe once collection is done.
            foreach ((Instruction ldfld, Instruction consumer, MethodReference target) in fusions)
            {
                ldfld.OpCode = OpCodes.Nop;
                ldfld.Operand = null;
                consumer.OpCode = OpCodes.Call;
                consumer.Operand = target;
            }

            foreach ((Instruction stfld, MethodReference target) in setAlls)
            {
                stfld.OpCode = OpCodes.Call;
                stfld.Operand = target;
            }

            foreach (Instruction stfld in ctorDrops)
            {
                // A field initializer is a serialized default, not a native write:
                // the storage is not attached during construction. Drop the store,
                // discarding the value then the target reference.
                stfld.OpCode = OpCodes.Pop;
                stfld.Operand = null;
                il.InsertAfter(stfld, il.Create(OpCodes.Pop));
            }
        }

        if (escapes.Count > 0)
        {
            throw new WeaverException(
                "a woven serialized array field is used in a shape the element-level rewrite cannot weave: " +
                "the whole array reference escapes, an element is taken by address, or the reference lives " +
                "across control flow. Read or assign individual elements, read the array's Length, or " +
                "replace the whole array (arr = new T[n]); a general read-modify-writeback of an element is " +
                "a later stage. Sites:\n" +
                string.Join("\n", escapes));
        }
    }

    /// <summary>
    /// Walk forward from a <c>ldfld arr</c> to the instruction that consumes the
    /// pushed array reference, simulating stack depth. Returns the consuming
    /// <c>ldelem</c>/<c>stelem</c>/<c>ldlen</c> and which access it is; on any other
    /// shape it records a loud escape and returns a null consumer.
    /// </summary>
    private static (Instruction? Consumer, ArrayAccess Access) FindArrayConsumer(
        MethodDefinition method, Instruction ldfld, HashSet<Instruction> branchTargets,
        List<string> escapes, WovenArrayField woven)
    {
        // Depth measured from just after the ldfld, where the array is the sole
        // tracked item at slot 0 (depth 1). It is consumed by the instruction whose
        // pops reach back through that slot (post-pop depth < 1).
        const int guardDepth = 1;
        int depth = guardDepth;

        for (Instruction? cur = ldfld.Next; cur is not null; cur = cur.Next)
        {
            if (branchTargets.Contains(cur))
            {
                escapes.Add(EscapeMessage(woven, method, cur,
                    "the array reference reaches a branch target while live"));
                return (null, default);
            }

            (int pops, int pushes) = StackDelta(cur);
            if (pops == PopAllSentinel)
            {
                escapes.Add(EscapeMessage(woven, method, cur,
                    "the array reference is cleared by a stack-emptying instruction"));
                return (null, default);
            }

            if (depth - pops < guardDepth)
            {
                // cur pops the array's slot; it must be an element/length op with the
                // array as its (deepest) array operand.
                if (IsLdelem(cur.OpCode) && depth == guardDepth + 1)
                {
                    return (cur, ArrayAccess.Get);
                }

                if (IsStelem(cur.OpCode) && depth == guardDepth + 2)
                {
                    return (cur, ArrayAccess.Set);
                }

                if (cur.OpCode == OpCodes.Ldlen && depth == guardDepth)
                {
                    return (cur, ArrayAccess.Length);
                }

                if (cur.OpCode == OpCodes.Ldelema)
                {
                    escapes.Add(EscapeMessage(woven, method, cur,
                        "an array element is taken by address (ldelema), the read-modify-writeback shape a later stage handles"));
                    return (null, default);
                }

                escapes.Add(EscapeMessage(woven, method, cur,
                    "the whole array reference escapes to a non-element operation"));
                return (null, default);
            }

            if (IsFlowBreak(cur.OpCode))
            {
                escapes.Add(EscapeMessage(woven, method, cur,
                    "the array reference is live across control flow"));
                return (null, default);
            }

            depth += pushes - pops;
        }

        escapes.Add(EscapeMessage(woven, method, ldfld,
            "the array reference is never consumed by an element or length access"));
        return (null, default);
    }

    private static string EscapeMessage(
        WovenArrayField woven, MethodDefinition method, Instruction at, string reason)
        => $"  {woven.DeclaringType.FullName}.{woven.Field.Name} (array): {reason} in " +
           $"{method.FullName} at IL_{at.Offset:x4}";

    // ------------------------------------------------------------------
    // List call-site rewrite (shim getter + member/foreach redirect)
    // ------------------------------------------------------------------

    /// <summary>How a woven <c>List&lt;T&gt;</c> load's single consumer is handled.</summary>
    private enum ListConsumerKind
    {
        /// <summary>A concrete <c>List&lt;T&gt;</c> member call redirected to the live view.</summary>
        Member,

        /// <summary>A <c>foreach</c>: the struct-enumerator call, local, and members retyped.</summary>
        Foreach,

        /// <summary>Use as an interface the live view implements (LINQ, <c>IList&lt;T&gt;</c>, …): left as-is.</summary>
        Escape,

        /// <summary>A shape the live view cannot weave: a loud, actionable diagnostic.</summary>
        Diagnostic,
    }

    private readonly struct ListConsumer
    {
        private ListConsumer(
            ListConsumerKind kind, Instruction? consumer, MethodReference? target,
            VariableDefinition? enumeratorLocal, string? diagnostic)
        {
            Kind = kind;
            Consumer = consumer;
            Target = target;
            EnumeratorLocal = enumeratorLocal;
            Diagnostic = diagnostic;
        }

        public ListConsumerKind Kind { get; }
        public Instruction? Consumer { get; }
        public MethodReference? Target { get; }
        public VariableDefinition? EnumeratorLocal { get; }
        public string? Diagnostic { get; }

        public static ListConsumer Member(Instruction consumer, MethodReference target)
            => new(ListConsumerKind.Member, consumer, target, null, null);

        public static ListConsumer Foreach(Instruction consumer, MethodReference target, VariableDefinition local)
            => new(ListConsumerKind.Foreach, consumer, target, local, null);

        public static ListConsumer Escape()
            => new(ListConsumerKind.Escape, null, null, null, null);

        public static ListConsumer Diag(string reason)
            => new(ListConsumerKind.Diagnostic, null, null, null, reason);
    }

    /// <summary>
    /// Rewrite every woven <c>List&lt;T&gt;</c> field's access onto the live
    /// <c>AcaciaScriptList&lt;T&gt;</c> view. Each <c>ldfld</c> becomes a call to the
    /// per-field shim getter; the single instruction that consumes the pushed
    /// reference — found by simulating the stack forward from the load — decides the
    /// rest: a concrete <c>List&lt;T&gt;</c> member call has its token redirected to
    /// the identically-signatured view member; a <c>foreach</c> also retypes the
    /// struct-enumerator local and redirects its members; use as any interface the
    /// view implements (LINQ over <c>IEnumerable&lt;T&gt;</c>, an <c>IList&lt;T&gt;</c>
    /// sink) is left untouched because the view <em>is</em> that interface. A
    /// whole-list <c>stfld</c> becomes the set-all forwarder (or is dropped in a
    /// constructor, like a field initializer). An unsupported member, a hand-off to a
    /// concrete <c>List&lt;T&gt;</c> sink, or an <c>ldflda</c> is a loud, actionable
    /// error naming the type, field, method, and IL offset.
    /// </summary>
    private static void RewriteListFieldAccess(
        ModuleDefinition module, WeaveApi api,
        List<MethodDefinition> methods, Dictionary<FieldDefinition, WovenListField> listPlan)
    {
        if (listPlan.Count == 0)
        {
            return;
        }

        var diagnostics = new List<string>();

        foreach (MethodDefinition method in methods)
        {
            bool isConstructor = method.IsConstructor && !method.IsStatic;
            ILProcessor il = method.Body.GetILProcessor();

            var ldfldRewrites = new List<(Instruction Ldfld, MethodReference ShimGetter)>();
            var callRedirects = new List<(Instruction Consumer, MethodReference Target)>();
            var foreachLoops = new List<(VariableDefinition Local, WovenListField Woven)>();
            var setAlls = new List<(Instruction Stfld, MethodReference Target)>();
            var ctorDrops = new List<Instruction>();

            foreach (Instruction instruction in method.Body.Instructions.ToArray())
            {
                if (instruction.Operand is not FieldReference fieldReference)
                {
                    continue;
                }

                FieldDefinition? definition = fieldReference.Resolve();
                if (definition is null || !listPlan.TryGetValue(definition, out WovenListField? woven))
                {
                    continue;
                }

                if (instruction.OpCode == OpCodes.Ldfld)
                {
                    ListConsumer result = FindListConsumer(module, api, method, instruction, woven);
                    switch (result.Kind)
                    {
                        case ListConsumerKind.Member:
                            ldfldRewrites.Add((instruction, woven.ShimGetter));
                            callRedirects.Add((result.Consumer!, result.Target!));
                            break;
                        case ListConsumerKind.Foreach:
                            ldfldRewrites.Add((instruction, woven.ShimGetter));
                            callRedirects.Add((result.Consumer!, result.Target!));
                            foreachLoops.Add((result.EnumeratorLocal!, woven));
                            break;
                        case ListConsumerKind.Escape:
                            ldfldRewrites.Add((instruction, woven.ShimGetter));
                            break;
                        default:
                            diagnostics.Add(ListDiag(woven, method, instruction, result.Diagnostic!));
                            break;
                    }
                }
                else if (instruction.OpCode == OpCodes.Stfld)
                {
                    if (isConstructor)
                    {
                        ctorDrops.Add(instruction);
                    }
                    else
                    {
                        setAlls.Add((instruction, woven.SetAll));
                    }
                }
                else if (instruction.OpCode == OpCodes.Ldflda)
                {
                    diagnostics.Add(ListDiag(
                        woven, method, instruction, "the list field is taken by managed address (ldflda)"));
                }
            }

            // Apply after collecting. The operand/opcode swaps preserve per-instruction
            // net stack effects; only the constructor drop inserts (a trailing Pop),
            // which is safe once collection over the pristine stream is done.
            foreach ((Instruction ldfld, MethodReference shimGetter) in ldfldRewrites)
            {
                ldfld.OpCode = OpCodes.Call;
                ldfld.Operand = shimGetter;
            }

            foreach ((Instruction consumer, MethodReference target) in callRedirects)
            {
                consumer.Operand = target;
            }

            foreach ((VariableDefinition local, WovenListField woven) in foreachLoops)
            {
                RedirectForeachEnumerator(module, api, method, local, woven);
            }

            foreach ((Instruction stfld, MethodReference target) in setAlls)
            {
                stfld.OpCode = OpCodes.Call;
                stfld.Operand = target;
            }

            foreach (Instruction stfld in ctorDrops)
            {
                stfld.OpCode = OpCodes.Pop;
                stfld.Operand = null;
                il.InsertAfter(stfld, il.Create(OpCodes.Pop));
            }
        }

        if (diagnostics.Count > 0)
        {
            throw new WeaverException(
                "a woven serialized List<T> field is used in a shape the live-view rewrite cannot weave. The " +
                "supported surface is the indexer, Count, Add, Insert, Remove, RemoveAt, Clear, Contains, " +
                "IndexOf, CopyTo, ToArray, AddRange, foreach, whole-list assignment (list = new List<T>{ ... } " +
                "or list = null), and use as any interface List<T> implements (IEnumerable<T>/IList<T>/… — so " +
                "LINQ works). To hand the list to code that needs a concrete List<T>, pass list.ToList() for an " +
                "independent copy. Sites:\n" +
                string.Join("\n", diagnostics));
        }
    }

    /// <summary>
    /// Walk forward from a <c>ldfld list</c> to the single instruction that consumes
    /// the pushed reference, simulating stack depth. Unlike the array fusion the
    /// pushed value survives the rewrite (it becomes a shim), so the walk tolerates
    /// control flow in the argument region: it follows unconditional branches and
    /// falls through conditional ones (ECMA guarantees a consistent stack depth at
    /// every merge), which is what lets a cached-lambda argument — the shape LINQ
    /// emits — reach its call. Returns how the consumer is handled.
    /// </summary>
    private static ListConsumer FindListConsumer(
        ModuleDefinition module, WeaveApi api, MethodDefinition method, Instruction ldfld, WovenListField woven)
    {
        const int guardDepth = 1;
        int depth = guardDepth;
        var visited = new HashSet<Instruction>();

        for (Instruction? cur = ldfld.Next; cur is not null;)
        {
            if (!visited.Add(cur))
            {
                return ListConsumer.Diag("the list reference flows through a cycle before it is consumed");
            }

            if (cur.OpCode.Code is Code.Leave or Code.Leave_S)
            {
                return ListConsumer.Diag("the list reference is live across a protected-region exit (leave)");
            }

            (int pops, int pushes) = StackDelta(cur);
            if (pops == PopAllSentinel)
            {
                return ListConsumer.Diag("the list reference is cleared by a stack-emptying instruction");
            }

            if (depth - pops < guardDepth)
            {
                return ClassifyListConsumer(module, api, method, cur, depth, pops, woven);
            }

            depth += pushes - pops;

            if (cur.OpCode.FlowControl == FlowControl.Branch)
            {
                // Unconditional branch: its fall-through is dead code, so follow the
                // target (a ternary/short-circuit argument reconverges there).
                cur = cur.Operand as Instruction;
                continue;
            }

            if (cur.OpCode.FlowControl is FlowControl.Return or FlowControl.Throw)
            {
                // A terminal that did not consume the list (it is still live): the
                // straight-line value never reaches an access.
                return ListConsumer.Diag("the list reference reaches a return or throw without being consumed");
            }

            cur = cur.Next;
        }

        return ListConsumer.Diag("the list reference is never consumed by a member, foreach, or assignment");
    }

    /// <summary>
    /// Classify the instruction that consumes a woven list reference: a concrete
    /// <c>List&lt;T&gt;</c> member call (redirected, or a diagnostic if unsupported), a
    /// <c>foreach</c>, use through an interface the view implements or an argument the
    /// view satisfies (left as-is), or a concrete-<c>List&lt;T&gt;</c> hand-off/other
    /// escape (a diagnostic).
    /// </summary>
    private static ListConsumer ClassifyListConsumer(
        ModuleDefinition module, WeaveApi api, MethodDefinition method,
        Instruction cur, int depth, int pops, WovenListField woven)
    {
        if (cur.OpCode == OpCodes.Call || cur.OpCode == OpCodes.Callvirt || cur.OpCode == OpCodes.Newobj)
        {
            if (cur.Operand is not MethodReference called)
            {
                return ListConsumer.Diag("the list is consumed by a call with no method operand");
            }

            bool isInstanceCall = called.HasThis && cur.OpCode != OpCodes.Newobj;
            int listIndexFromBottom = pops - depth; // 0 = the deepest popped value.

            if (isInstanceCall && listIndexFromBottom == 0)
            {
                // The list is the call receiver.
                TypeDefinition? declaring = called.DeclaringType?.Resolve();
                if (declaring is not null && declaring.FullName == ListOpenTypeFullName)
                {
                    if (called.Name == "GetEnumerator" && called.Parameters.Count == 0)
                    {
                        return TryForeachConsumer(module, api, method, cur, woven);
                    }

                    MethodDefinition? shimMember = FindShimMember(api, called);
                    if (shimMember is null)
                    {
                        return ListConsumer.Diag(
                            $"the List<T> member '{called.Name}' has no live-view equivalent");
                    }

                    return ListConsumer.Member(cur, MakeMemberRef(module, shimMember, woven.ElementType));
                }

                if (declaring is not null &&
                    (declaring.FullName == ObjectFullName || api.ShimInterfaceClosure.Contains(declaring.FullName)))
                {
                    // A call through System.Object or an interface the view implements.
                    return ListConsumer.Escape();
                }

                return ListConsumer.Diag(
                    $"the list is the receiver of '{called.DeclaringType?.FullName}::{called.Name}', " +
                    "which the live view does not implement");
            }

            // The list is an argument to the call.
            int parameterIndex = listIndexFromBottom - (isInstanceCall ? 1 : 0);
            if (parameterIndex < 0 || parameterIndex >= called.Parameters.Count)
            {
                return ListConsumer.Diag("the list argument position could not be resolved");
            }

            return IsShimAssignable(api, called.Parameters[parameterIndex].ParameterType)
                ? ListConsumer.Escape()
                : ListConsumer.Diag(
                    $"the list is passed to '{called.DeclaringType?.FullName}::{called.Name}' as a concrete " +
                    "List<T> parameter");
        }

        TypeReference? sink = SinkTargetType(method, cur);
        if (sink is not null)
        {
            return IsShimAssignable(api, sink)
                ? ListConsumer.Escape()
                : ListConsumer.Diag("the list is stored into a concrete List<T> slot");
        }

        return ListConsumer.Diag("the list escapes to an operation the live view cannot satisfy");
    }

    /// <summary>
    /// Confirm a <c>foreach</c> shape — the struct enumerator stored straight into a
    /// local — and return the retargeted <c>GetEnumerator</c> call plus the local to
    /// retype. A non-struct enumerator (an <c>IEnumerator&lt;T&gt;</c> local) is a
    /// diagnostic: the view cannot retype it in place.
    /// </summary>
    private static ListConsumer TryForeachConsumer(
        ModuleDefinition module, WeaveApi api, MethodDefinition method, Instruction getEnumerator, WovenListField woven)
    {
        Instruction? store = getEnumerator.Next;
        while (store is not null && store.OpCode == OpCodes.Nop)
        {
            store = store.Next;
        }

        VariableDefinition? local = store is null ? null : StoreLocal(method, store);
        if (local is null)
        {
            return ListConsumer.Diag("a foreach over the list does not store its enumerator in a local");
        }

        TypeDefinition? localType = local.VariableType.Resolve();
        if (localType is null || localType.FullName != ListEnumeratorFullName)
        {
            return ListConsumer.Diag("a foreach over the list uses a non-struct enumerator the view cannot retype");
        }

        return ListConsumer.Foreach(
            getEnumerator, MakeMemberRef(module, api.ListGetEnumerator, woven.ElementType), local);
    }

    /// <summary>
    /// Retype a <c>foreach</c> enumerator local to the view's struct enumerator and
    /// redirect every member access on it — <c>get_Current</c>, <c>MoveNext</c>,
    /// <c>Dispose</c>, <c>Reset</c>, and the <c>constrained.</c> prefix the finally's
    /// <c>IDisposable.Dispose</c> carries — to the view's identically-named members.
    /// Keyed on the specific local so an unrelated <c>List&lt;T&gt;.Enumerator</c> in
    /// the same method is left alone.
    /// </summary>
    private static void RedirectForeachEnumerator(
        ModuleDefinition module, WeaveApi api, MethodDefinition method, VariableDefinition local, WovenListField woven)
    {
        GenericInstanceType closedEnumerator = MakeClosedType(module, api.AcaciaScriptListEnumeratorDef, woven.ElementType);
        local.VariableType = closedEnumerator;

        foreach (Instruction instruction in method.Body.Instructions)
        {
            if ((instruction.OpCode == OpCodes.Call || instruction.OpCode == OpCodes.Callvirt) &&
                instruction.Operand is MethodReference called &&
                called.DeclaringType?.Resolve()?.FullName == ListEnumeratorFullName &&
                instruction.Previous is Instruction receiver && LoadsLocalAddress(receiver, local))
            {
                MethodDefinition? shimMember = api.AcaciaScriptListEnumeratorDef.Methods.FirstOrDefault(
                    m => !m.IsStatic && m.Name == called.Name && m.Parameters.Count == called.Parameters.Count);
                if (shimMember is null)
                {
                    throw new WeaverException(
                        $"the foreach enumerator member '{called.Name}' has no live-view equivalent in " +
                        $"{method.FullName}; the List<T> live view cannot weave this loop.");
                }

                instruction.Operand = MakeMemberRef(module, shimMember, woven.ElementType);
            }
            else if (instruction.OpCode == OpCodes.Constrained &&
                     instruction.Operand is TypeReference constrained &&
                     constrained.Resolve()?.FullName == ListEnumeratorFullName &&
                     instruction.Previous is Instruction address && LoadsLocalAddress(address, local))
            {
                instruction.Operand = closedEnumerator;
            }
        }
    }

    /// <summary>The view member matching a concrete <c>List&lt;T&gt;</c> member by name and arity.</summary>
    private static MethodDefinition? FindShimMember(WeaveApi api, MethodReference called)
        => api.AcaciaScriptListDef.Methods.FirstOrDefault(
            m => !m.IsStatic && m.Name == called.Name && m.Parameters.Count == called.Parameters.Count);

    /// <summary>
    /// True when the live view is assignable to <paramref name="target"/>: it is
    /// <see cref="object"/> or an interface the view implements (which is exactly the
    /// interfaces <c>List&lt;T&gt;</c> implements). A concrete <c>List&lt;T&gt;</c>
    /// target is not assignable — the caller demands a real list.
    /// </summary>
    private static bool IsShimAssignable(WeaveApi api, TypeReference target)
    {
        TypeDefinition? resolved = target.Resolve();
        if (resolved is null)
        {
            return false;
        }

        if (resolved.FullName == ObjectFullName)
        {
            return true;
        }

        if (resolved.FullName == ListOpenTypeFullName)
        {
            return false;
        }

        return resolved.IsInterface && api.ShimInterfaceClosure.Contains(resolved.FullName);
    }

    /// <summary>The slot type a non-call consumer stores the list into, or null.</summary>
    private static TypeReference? SinkTargetType(MethodDefinition method, Instruction instruction)
    {
        switch (instruction.OpCode.Code)
        {
            case Code.Stloc_0:
            case Code.Stloc_1:
            case Code.Stloc_2:
            case Code.Stloc_3:
            case Code.Stloc_S:
            case Code.Stloc:
                return StoreLocal(method, instruction)?.VariableType;
            case Code.Starg_S:
            case Code.Starg:
                return (instruction.Operand as ParameterReference)?.ParameterType;
            case Code.Stfld:
            case Code.Stsfld:
                return (instruction.Operand as FieldReference)?.FieldType;
            case Code.Ret:
                return method.ReturnType.MetadataType == MetadataType.Void ? null : method.ReturnType;
            default:
                return null;
        }
    }

    private static VariableDefinition? StoreLocal(MethodDefinition method, Instruction instruction)
    {
        switch (instruction.OpCode.Code)
        {
            case Code.Stloc_0:
                return VariableAt(method, 0);
            case Code.Stloc_1:
                return VariableAt(method, 1);
            case Code.Stloc_2:
                return VariableAt(method, 2);
            case Code.Stloc_3:
                return VariableAt(method, 3);
            case Code.Stloc_S:
            case Code.Stloc:
                return instruction.Operand as VariableDefinition;
            default:
                return null;
        }
    }

    private static VariableDefinition? VariableAt(MethodDefinition method, int index)
        => index < method.Body.Variables.Count ? method.Body.Variables[index] : null;

    private static bool LoadsLocalAddress(Instruction instruction, VariableDefinition local)
        => (instruction.OpCode.Code is Code.Ldloca or Code.Ldloca_S) &&
           ReferenceEquals(instruction.Operand, local);

    private static string ListDiag(WovenListField woven, MethodDefinition method, Instruction at, string reason)
        => $"  {woven.DeclaringType.FullName}.{woven.Field.Name} (List): {reason} in " +
           $"{method.FullName} at IL_{at.Offset:x4}";

    private static HashSet<Instruction> CollectBranchTargets(MethodDefinition method)
    {
        var targets = new HashSet<Instruction>();
        foreach (Instruction instruction in method.Body.Instructions)
        {
            switch (instruction.Operand)
            {
                case Instruction single:
                    targets.Add(single);
                    break;
                case Instruction[] many:
                    foreach (Instruction target in many)
                    {
                        targets.Add(target);
                    }

                    break;
            }
        }

        // Exception-handler entry points are reached without a branch operand.
        if (method.Body.HasExceptionHandlers)
        {
            foreach (ExceptionHandler handler in method.Body.ExceptionHandlers)
            {
                if (handler.TryStart is not null)
                {
                    targets.Add(handler.TryStart);
                }

                if (handler.HandlerStart is not null)
                {
                    targets.Add(handler.HandlerStart);
                }

                if (handler.FilterStart is not null)
                {
                    targets.Add(handler.FilterStart);
                }
            }
        }

        return targets;
    }

    private const int PopAllSentinel = int.MaxValue;

    private static (int Pops, int Pushes) StackDelta(Instruction instruction)
        => (PopCount(instruction), PushCount(instruction));

    private static int PopCount(Instruction instruction)
    {
        switch (instruction.OpCode.StackBehaviourPop)
        {
            case StackBehaviour.Pop0:
                return 0;
            case StackBehaviour.Pop1:
            case StackBehaviour.Popi:
            case StackBehaviour.Popref:
                return 1;
            case StackBehaviour.Pop1_pop1:
            case StackBehaviour.Popi_pop1:
            case StackBehaviour.Popi_popi:
            case StackBehaviour.Popi_popi8:
            case StackBehaviour.Popi_popr4:
            case StackBehaviour.Popi_popr8:
            case StackBehaviour.Popref_pop1:
            case StackBehaviour.Popref_popi:
                return 2;
            case StackBehaviour.Popi_popi_popi:
            case StackBehaviour.Popref_popi_popi:
            case StackBehaviour.Popref_popi_popi8:
            case StackBehaviour.Popref_popi_popr4:
            case StackBehaviour.Popref_popi_popr8:
            case StackBehaviour.Popref_popi_popref:
                return 3;
            case StackBehaviour.PopAll:
                return PopAllSentinel;
            case StackBehaviour.Varpop:
                return VarPop(instruction);
            default:
                return 0;
        }
    }

    private static int PushCount(Instruction instruction)
    {
        switch (instruction.OpCode.StackBehaviourPush)
        {
            case StackBehaviour.Push0:
                return 0;
            case StackBehaviour.Push1:
            case StackBehaviour.Pushi:
            case StackBehaviour.Pushi8:
            case StackBehaviour.Pushr4:
            case StackBehaviour.Pushr8:
            case StackBehaviour.Pushref:
                return 1;
            case StackBehaviour.Push1_push1:
                return 2;
            case StackBehaviour.Varpush:
                return VarPush(instruction);
            default:
                return 0;
        }
    }

    private static int VarPop(Instruction instruction)
    {
        OpCode op = instruction.OpCode;
        if (op.Code == Code.Ret)
        {
            // A method return is treated as a control-flow break before it is ever
            // reached with the array live, so its pop count is immaterial.
            return 0;
        }

        if (instruction.Operand is IMethodSignature signature)
        {
            int count = signature.Parameters.Count;
            if (signature.HasThis && !signature.ExplicitThis && op.Code != Code.Newobj)
            {
                count++;
            }

            if (op.Code == Code.Calli)
            {
                count++; // the function pointer argument
            }

            return count;
        }

        return 0;
    }

    private static int VarPush(Instruction instruction)
    {
        OpCode op = instruction.OpCode;
        if (op.Code == Code.Newobj)
        {
            return 1;
        }

        if (instruction.Operand is IMethodSignature signature)
        {
            return signature.ReturnType is not null && signature.ReturnType.MetadataType != MetadataType.Void
                ? 1
                : 0;
        }

        return 0;
    }

    private static bool IsLdelem(OpCode op) => op.Code is
        Code.Ldelem_I or Code.Ldelem_I1 or Code.Ldelem_I2 or Code.Ldelem_I4 or Code.Ldelem_I8
        or Code.Ldelem_U1 or Code.Ldelem_U2 or Code.Ldelem_U4 or Code.Ldelem_R4 or Code.Ldelem_R8
        or Code.Ldelem_Ref or Code.Ldelem_Any;

    private static bool IsStelem(OpCode op) => op.Code is
        Code.Stelem_I or Code.Stelem_I1 or Code.Stelem_I2 or Code.Stelem_I4 or Code.Stelem_I8
        or Code.Stelem_R4 or Code.Stelem_R8 or Code.Stelem_Ref or Code.Stelem_Any;

    private static bool IsFlowBreak(OpCode op) => op.FlowControl is
        FlowControl.Branch or FlowControl.Cond_Branch or FlowControl.Return or FlowControl.Throw;

    // ------------------------------------------------------------------
    // Woven-field metadata attribute
    // ------------------------------------------------------------------

    private static void StampWovenFieldAttributes(
        ModuleDefinition module, WeaveApi api, IEnumerable<WovenTableRecord> wovenFields)
    {
        foreach (var group in wovenFields
            .GroupBy(w => w.DeclaringType)
            .OrderBy(g => g.Key.FullName, System.StringComparer.Ordinal))
        {
            string table = string.Join(";", group
                .OrderBy(w => w.Offset)
                .Select(w => $"{w.Name}:{w.Offset}:{w.Size}:{w.Tag}"));

            var attribute = new CustomAttribute(api.WovenFieldsAttributeCtor);
            attribute.ConstructorArguments.Add(
                new CustomAttributeArgument(module.TypeSystem.String, table));
            group.Key.CustomAttributes.Add(attribute);
        }
    }

    // ------------------------------------------------------------------
    // Model
    // ------------------------------------------------------------------

    private sealed record ManifestField(string Name, int Size, int Align, byte Tag);

    private sealed record ManifestDynamicField(string Name, int Kind, byte ValueTag, byte ElementTag);

    private sealed record ManifestType(
        string FullName, List<ManifestField> FixedFields, List<ManifestDynamicField> DynamicFields);

    /// <summary>One row of a type's <c>[AcaciaWovenFields]</c> table.</summary>
    private sealed record WovenTableRecord(
        TypeDefinition DeclaringType, string Name, int Offset, int Size, byte Tag);

    /// <summary>
    /// A woven single-dimension array field: the removed backing array field plus
    /// the four forwarders its element/length/whole-array call sites now target.
    /// </summary>
    private sealed class WovenArrayField
    {
        public WovenArrayField(
            TypeDefinition declaringType, FieldDefinition field, byte elementTag,
            TypeReference elementType, ElementMarshalKind elementKind, TypeReference refTypeArg)
        {
            DeclaringType = declaringType;
            Field = field;
            ElementTag = elementTag;
            ElementType = elementType;
            ElementKind = elementKind;
            RefTypeArg = refTypeArg;
        }

        public TypeDefinition DeclaringType { get; }
        public FieldDefinition Field { get; }

        /// <summary>The dynamic tag of one element (0..12/14..16 value, 13 string, 17/18 ref).</summary>
        public byte ElementTag { get; }

        /// <summary>The imported element type; the generic argument of the value helpers.</summary>
        public TypeReference ElementType { get; }

        /// <summary>How one element is marshaled (value/string/asset-ref/node-ref/component-ref).</summary>
        public ElementMarshalKind ElementKind { get; }

        /// <summary>
        /// The generic argument for a reference read helper: the asset type of an
        /// <c>AssetRef&lt;T&gt;</c> element, or the element type itself for a node/
        /// component element. Equal to the element type for value/string elements.
        /// </summary>
        public TypeReference RefTypeArg { get; }

        /// <summary>Whether the element is a string (routed through the string element helpers).</summary>
        public bool IsStringElement => ElementKind == ElementMarshalKind.String;

        public MethodDefinition Getter { get; set; } = null!;
        public MethodDefinition Setter { get; set; } = null!;
        public MethodDefinition Length { get; set; } = null!;
        public MethodDefinition SetAll { get; set; } = null!;
    }

    /// <summary>
    /// A woven <c>List&lt;T&gt;</c> field: the removed backing list field plus the
    /// per-instance shim cache, the lazily-binding shim getter each <c>ldfld</c> now
    /// calls, and the whole-list set-all forwarder a field assignment now calls.
    /// </summary>
    private sealed class WovenListField
    {
        public WovenListField(
            TypeDefinition declaringType, FieldDefinition field, byte elementTag,
            TypeReference elementType, ElementMarshalKind elementKind)
        {
            DeclaringType = declaringType;
            Field = field;
            ElementTag = elementTag;
            ElementType = elementType;
            ElementKind = elementKind;
        }

        public TypeDefinition DeclaringType { get; }
        public FieldDefinition Field { get; }

        /// <summary>The dynamic tag of one element (0..12/14..16 value, 13 string, 17/18 ref).</summary>
        public byte ElementTag { get; }

        /// <summary>The imported element type; the generic argument of the view and its members.</summary>
        public TypeReference ElementType { get; }

        /// <summary>How one element is marshaled (value/string/asset-ref/node-ref/component-ref).</summary>
        public ElementMarshalKind ElementKind { get; }

        /// <summary>Whether the element is a string (routed through the string element path).</summary>
        public bool IsStringElement => ElementKind == ElementMarshalKind.String;

        public FieldDefinition ShimCache { get; set; } = null!;
        public MethodDefinition ShimGetter { get; set; } = null!;
        public MethodDefinition SetAll { get; set; } = null!;
    }

    private sealed class WovenField
    {
        public WovenField(
            TypeDefinition declaringType, FieldDefinition field, int offset, int size, byte tag,
            FieldWeaveKind kind, TypeReference? referenceElement)
        {
            DeclaringType = declaringType;
            Field = field;
            Offset = offset;
            Size = size;
            Tag = tag;
            Kind = kind;
            ReferenceElement = referenceElement;
        }

        public TypeDefinition DeclaringType { get; }
        public FieldDefinition Field { get; }
        public int Offset { get; }
        public int Size { get; }
        public byte Tag { get; }
        public FieldWeaveKind Kind { get; }

        /// <summary>
        /// The generic argument for a reference accessor: the asset element type
        /// for an <see cref="FieldWeaveKind.AssetRef"/>, or the field type itself
        /// for a node/component ref. Null for a value field.
        /// </summary>
        public TypeReference? ReferenceElement { get; }

        /// <summary>
        /// The private per-instance <c>ScriptStringFieldCache</c> field the string
        /// accessors read/write by reference. Null for every non-string kind.
        /// </summary>
        public FieldDefinition? CacheField { get; set; }

        public MethodDefinition Getter { get; set; } = null!;
        public MethodDefinition Setter { get; set; } = null!;
    }

    // ------------------------------------------------------------------
    // Resolved engine / framework API, imported once per weave.
    // ------------------------------------------------------------------

    private sealed class WeaveApi
    {
        public WeaveApi(ModuleDefinition module)
        {
            GetBlobSpan = ResolveGetBlobSpan(module);

            // System.Span<byte> and its ref-returning indexer, referenced through
            // the module's own core library so no new reference is introduced.
            var spanOpen = new TypeReference(
                "System", "Span`1", module, module.TypeSystem.CoreLibrary)
            {
                IsValueType = true,
            };
            var spanParameter = new GenericParameter(spanOpen);
            spanOpen.GenericParameters.Add(spanParameter);

            var spanByte = new GenericInstanceType(spanOpen);
            spanByte.GenericArguments.Add(module.TypeSystem.Byte);
            SpanByte = spanByte;

            var getItem = new MethodReference("get_Item", new ByReferenceType(spanParameter), spanByte)
            {
                HasThis = true,
            };
            getItem.Parameters.Add(new ParameterDefinition(module.TypeSystem.Int32));
            SpanByteGetItem = getItem;

            var unsafeType = new TypeReference(
                "System.Runtime.CompilerServices", "Unsafe", module, module.TypeSystem.CoreLibrary);

            var read = new MethodReference("ReadUnaligned", module.TypeSystem.Void, unsafeType)
            {
                HasThis = false,
            };
            var readT = new GenericParameter("T", read);
            read.GenericParameters.Add(readT);
            read.ReturnType = readT;
            read.Parameters.Add(new ParameterDefinition(new ByReferenceType(module.TypeSystem.Byte)));
            ReadUnaligned = read;

            var write = new MethodReference("WriteUnaligned", module.TypeSystem.Void, unsafeType)
            {
                HasThis = false,
            };
            var writeT = new GenericParameter("T", write);
            write.GenericParameters.Add(writeT);
            write.Parameters.Add(new ParameterDefinition(new ByReferenceType(module.TypeSystem.Byte)));
            write.Parameters.Add(new ParameterDefinition(writeT));
            WriteUnaligned = write;

            WovenFieldsAttributeCtor = ResolveWovenFieldsAttributeCtor(module);

            // The reference-materialization helpers on AcaciaScript. Resolved
            // whenever an assembly is woven; a reference field routes its accessors
            // through the matching helper. Only ever invoked for a ref field, so a
            // value-only weave never touches these beyond resolving them.
            ReadAssetRefField = ResolveScriptMethod(module, "ReadAssetRefField");
            WriteAssetRefField = ResolveScriptMethod(module, "WriteAssetRefField");
            ReadNodeRefField = ResolveScriptMethod(module, "ReadNodeRefField");
            WriteNodeRefField = ResolveScriptMethod(module, "WriteNodeRefField");
            ReadComponentRefField = ResolveScriptMethod(module, "ReadComponentRefField");
            WriteComponentRefField = ResolveScriptMethod(module, "WriteComponentRefField");

            // The string-field accessors and the cache struct that backs them.
            // Resolved eagerly like the reference helpers; a string weave threads
            // the cache field by reference through these two calls.
            ReadStringField = ResolveScriptMethod(module, "ReadStringField");
            WriteStringField = ResolveScriptMethod(module, "WriteStringField");
            TypeDefinition cacheType = ResolveEngineType(
                module, ScriptStringFieldCacheFullName, out bool cacheLocal);
            ScriptStringFieldCache = cacheLocal ? cacheType : module.ImportReference(cacheType);

            // The woven single-dimension array element/length/whole-array helpers.
            // The value helpers are open generic over the element type; the string
            // helpers and the length probe are non-generic. Resolved eagerly; a weave
            // with no array fields simply never emits a call to them.
            ReadArrayLength = ResolveScriptMethod(module, "ReadArrayLength");
            ReadArrayElementValue = ResolveScriptMethod(module, "ReadArrayElementValue");
            WriteArrayElementValue = ResolveScriptMethod(module, "WriteArrayElementValue");
            ReadArrayElementString = ResolveScriptMethod(module, "ReadArrayElementString");
            WriteArrayElementString = ResolveScriptMethod(module, "WriteArrayElementString");
            WriteArrayValue = ResolveScriptMethod(module, "WriteArrayValue");
            WriteArrayStringValue = ResolveScriptMethod(module, "WriteArrayStringValue");

            // Reference-element array accessors. The AssetRef reads/writes and the
            // per-element AssetRef write are generic over the element's asset type; the
            // Node/Component per-element writes are non-generic (assignability covers the
            // element), while the reads are generic over the element type. The whole-array
            // ref writers take the strongly-typed source array (covariance carries refs).
            ReadArrayElementAssetRef = ResolveScriptMethod(module, "ReadArrayElementAssetRef");
            WriteArrayElementAssetRef = ResolveScriptMethod(module, "WriteArrayElementAssetRef");
            ReadArrayElementNode = ResolveScriptMethod(module, "ReadArrayElementNode");
            WriteArrayElementNodeRef = ResolveScriptMethod(module, "WriteArrayElementNodeRef");
            ReadArrayElementComponent = ResolveScriptMethod(module, "ReadArrayElementComponent");
            WriteArrayElementComponentRef = ResolveScriptMethod(module, "WriteArrayElementComponentRef");
            WriteArrayAssetRefValue = ResolveScriptMethod(module, "WriteArrayAssetRefValue");
            WriteArrayNodeRefValue = ResolveScriptMethod(module, "WriteArrayNodeRefValue");
            WriteArrayComponentRefValue = ResolveScriptMethod(module, "WriteArrayComponentRefValue");

            // The woven List<T> live view (AcaciaScriptList`1) and the AcaciaScript
            // helpers its shim getters and set-all forwarders call. The view type
            // definition drives member lookup, the interface closure, and the nested
            // struct enumerator; a weave with no list fields never emits a call.
            CreateListShim = ResolveScriptMethod(module, "CreateListShim");
            WriteWholeListValue = ResolveScriptMethod(module, "WriteWholeListValue");
            WriteWholeListStrings = ResolveScriptMethod(module, "WriteWholeListStrings");

            // Reference-element list shims. Each ref factory is generic over the element
            // type and bakes the tag plus the resolve/extract marshaling delegates, so its
            // getter emission passes only the field name. The whole-list ref writers are
            // generic over the element type and take (name, List<E>).
            CreateAssetRefListShim = ResolveScriptMethod(module, "CreateAssetRefListShim");
            CreateNodeRefListShim = ResolveScriptMethod(module, "CreateNodeRefListShim");
            CreateComponentRefListShim = ResolveScriptMethod(module, "CreateComponentRefListShim");
            WriteWholeListAssetRefs = ResolveScriptMethod(module, "WriteWholeListAssetRefs");
            WriteWholeListNodeRefs = ResolveScriptMethod(module, "WriteWholeListNodeRefs");
            WriteWholeListComponentRefs = ResolveScriptMethod(module, "WriteWholeListComponentRefs");
            TypeDefinition listViewDef = ResolveEngineType(module, AcaciaScriptListOpenTypeName, out _);
            AcaciaScriptListDef = listViewDef;
            AcaciaScriptListEnumeratorDef = listViewDef.NestedTypes.First(t => t.Name == "Enumerator");
            ListGetEnumerator = listViewDef.Methods.First(
                m => m.Name == "GetEnumerator" && !m.IsStatic && m.Parameters.Count == 0);

            var closure = new HashSet<string>(System.StringComparer.Ordinal);
            CollectInterfaceClosure(listViewDef, closure);
            ShimInterfaceClosure = closure;
        }

        public MethodReference GetBlobSpan { get; }
        public TypeReference SpanByte { get; }
        public MethodReference SpanByteGetItem { get; }
        public MethodReference ReadUnaligned { get; }
        public MethodReference WriteUnaligned { get; }
        public MethodReference WovenFieldsAttributeCtor { get; }
        public MethodReference ReadAssetRefField { get; }
        public MethodReference WriteAssetRefField { get; }
        public MethodReference ReadNodeRefField { get; }
        public MethodReference WriteNodeRefField { get; }
        public MethodReference ReadComponentRefField { get; }
        public MethodReference WriteComponentRefField { get; }
        public MethodReference ReadStringField { get; }
        public MethodReference WriteStringField { get; }
        public TypeReference ScriptStringFieldCache { get; }
        public MethodReference ReadArrayLength { get; }
        public MethodReference ReadArrayElementValue { get; }
        public MethodReference WriteArrayElementValue { get; }
        public MethodReference ReadArrayElementString { get; }
        public MethodReference WriteArrayElementString { get; }
        public MethodReference WriteArrayValue { get; }
        public MethodReference WriteArrayStringValue { get; }
        public MethodReference ReadArrayElementAssetRef { get; }
        public MethodReference WriteArrayElementAssetRef { get; }
        public MethodReference ReadArrayElementNode { get; }
        public MethodReference WriteArrayElementNodeRef { get; }
        public MethodReference ReadArrayElementComponent { get; }
        public MethodReference WriteArrayElementComponentRef { get; }
        public MethodReference WriteArrayAssetRefValue { get; }
        public MethodReference WriteArrayNodeRefValue { get; }
        public MethodReference WriteArrayComponentRefValue { get; }
        public MethodReference CreateListShim { get; }
        public MethodReference WriteWholeListValue { get; }
        public MethodReference WriteWholeListStrings { get; }
        public MethodReference CreateAssetRefListShim { get; }
        public MethodReference CreateNodeRefListShim { get; }
        public MethodReference CreateComponentRefListShim { get; }
        public MethodReference WriteWholeListAssetRefs { get; }
        public MethodReference WriteWholeListNodeRefs { get; }
        public MethodReference WriteWholeListComponentRefs { get; }

        /// <summary>The open <c>AcaciaScriptList`1</c> view definition (member lookup source).</summary>
        public TypeDefinition AcaciaScriptListDef { get; }

        /// <summary>The nested <c>AcaciaScriptList`1/Enumerator</c> struct definition.</summary>
        public TypeDefinition AcaciaScriptListEnumeratorDef { get; }

        /// <summary>The view's public struct-returning <c>GetEnumerator</c> a foreach binds to.</summary>
        public MethodDefinition ListGetEnumerator { get; }

        /// <summary>
        /// The full names of every interface the view implements (its interface
        /// closure) — used to decide whether a list use is a live-view-satisfiable
        /// interface escape (LINQ, an <c>IList&lt;T&gt;</c> sink) or a concrete
        /// <c>List&lt;T&gt;</c> hand-off that needs a diagnostic.
        /// </summary>
        public HashSet<string> ShimInterfaceClosure { get; }

        private static void CollectInterfaceClosure(TypeDefinition type, HashSet<string> closure)
        {
            foreach (InterfaceImplementation implementation in type.Interfaces)
            {
                TypeDefinition? resolved = implementation.InterfaceType.Resolve();
                if (resolved is not null && closure.Add(resolved.FullName))
                {
                    CollectInterfaceClosure(resolved, closure);
                }
            }
        }

        private static MethodReference ResolveGetBlobSpan(ModuleDefinition module)
            => ResolveScriptMethod(module, GetBlobSpanMethodName);

        /// <summary>
        /// Resolve a non-static instance method on <c>AcaciaScript</c> by name,
        /// importing it when the engine is a referenced assembly rather than the
        /// module being woven. The reference and blob helpers are the only members
        /// the weaver calls, and each name is unique on the type.
        /// </summary>
        private static MethodReference ResolveScriptMethod(ModuleDefinition module, string name)
        {
            TypeDefinition scriptType = ResolveEngineType(module, AcaciaScriptFullName, out bool local);
            MethodDefinition method = scriptType.Methods.FirstOrDefault(
                m => m.Name == name && !m.IsStatic)
                ?? throw new WeaverException(
                    $"'{AcaciaScriptFullName}' has no instance method '{name}'; the referenced engine " +
                    "assembly predates the field weaver's reference-field accessors.");
            return local ? method : module.ImportReference(method);
        }

        private static MethodReference ResolveWovenFieldsAttributeCtor(ModuleDefinition module)
        {
            TypeDefinition attributeType = ResolveEngineType(
                module, WovenFieldsAttributeFullName, out bool local);
            MethodDefinition ctor = attributeType.Methods.FirstOrDefault(
                m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 1)
                ?? throw new WeaverException(
                    $"'{WovenFieldsAttributeFullName}' has no single-argument constructor; the referenced " +
                    "engine assembly predates the field weaver.");
            return local ? ctor : module.ImportReference(ctor);
        }

        // The engine defines these types. When the engine weaves itself the types
        // live in the module being rewritten (no self-reference to resolve);
        // otherwise they come from the referenced engine implementation assembly.
        private static TypeDefinition ResolveEngineType(
            ModuleDefinition module, string fullName, out bool local)
        {
            TypeDefinition? inModule = module.GetType(fullName);
            if (inModule is not null)
            {
                local = true;
                return inModule;
            }

            local = false;
            AssemblyNameReference engineReference = module.AssemblyReferences
                .FirstOrDefault(reference => reference.Name == EngineAssemblyName)
                ?? throw new WeaverException(
                    $"target assembly '{module.Assembly.Name.Name}' neither defines nor references " +
                    $"'{fullName}' (no '{EngineAssemblyName}' reference); the field weaver cannot locate " +
                    "the engine type it rewrites against.");

            AssemblyDefinition engineAssembly;
            try
            {
                engineAssembly = module.AssemblyResolver.Resolve(engineReference);
            }
            catch (AssemblyResolutionException ex)
            {
                throw new WeaverException(
                    $"could not resolve '{EngineAssemblyName}' from the supplied reference paths; the field " +
                    "weaver needs the engine implementation assembly to import the blob accessor.",
                    ex);
            }

            return engineAssembly.MainModule.GetType(fullName)
                ?? throw new WeaverException(
                    $"'{EngineAssemblyName}' does not define '{fullName}'; the referenced engine assembly " +
                    "predates the field weaver.");
        }
    }
}
