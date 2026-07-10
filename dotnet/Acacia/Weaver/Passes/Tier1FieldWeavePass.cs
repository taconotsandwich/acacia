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
    /// Lists (kind 2) and dictionaries (kind 3) are not yet woven.
    /// </summary>
    private const int DynamicArrayKind = 1;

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

    private const string NodeFullName = "Acacia.Engine.Node";
    private const string ComponentFullName = "Acacia.Engine.Component";
    private const string AssetRefOpenTypeName = "Acacia.Engine.AssetRef`1";
    private const string StringFullName = "System.String";
    private const string ScriptStringFieldCacheFullName = "Acacia.Engine.ScriptStringFieldCache";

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
        if (plan.Count == 0 && arrayPlan.Count == 0)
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

        // Rewrite array element/length/whole-array access first (it fuses the
        // ldfld+ldelem/stelem/ldlen pairs by stack simulation over the pristine
        // stream), then the scalar/reference/string field access. The two rewrites
        // touch disjoint fields, and each mutation preserves per-instruction net
        // stack effects, so their order does not affect the other's analysis.
        RewriteArrayFieldAccess(methodsToRewrite, arrayPlan);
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

        StampWovenFieldAttributes(module, api, WovenTableRecords(plan.Values, arrayPlan.Values));
        return true;
    }

    /// <summary>
    /// The flattened woven-fields metadata records for both the scalar/reference/
    /// string fields and the dynamic array fields, stamped into the per-type
    /// <c>[AcaciaWovenFields]</c> table. An array carries no fixed blob slot, so it
    /// is recorded with offset/size 0 and the dynamic-array tag.
    /// </summary>
    private static IEnumerable<WovenTableRecord> WovenTableRecords(
        IEnumerable<WovenField> scalarFields, IEnumerable<WovenArrayField> arrayFields)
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
                    dynamicField.ElementTag > MaxDynamicScalarTag)
                {
                    // Not an array, or a reference-element array (tags 17/18) that is
                    // not yet woven; leave it on the managed sync path.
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

                bool isStringElement = dynamicField.ElementTag == DynamicStringTypeTag;
                plan.Add(definition, new WovenArrayField(
                    declaring,
                    definition,
                    dynamicField.ElementTag,
                    module.ImportReference(arrayType.ElementType),
                    isStringElement));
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
        if (woven.IsStringElement)
        {
            il.Emit(OpCodes.Call, api.ReadArrayElementString);
        }
        else
        {
            il.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
            il.Emit(OpCodes.Call, GenericArrayHelper(module, api.ReadArrayElementValue, woven));
        }

        il.Emit(OpCodes.Ret);
    }

    private static void EmitArraySetterBody(ModuleDefinition module, WeaveApi api, MethodDefinition setter, WovenArrayField woven)
    {
        ILProcessor il = setter.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldstr, woven.Field.Name);
        il.Emit(OpCodes.Ldarg_1);
        if (woven.IsStringElement)
        {
            il.Emit(OpCodes.Ldarg_2);
            il.Emit(OpCodes.Call, api.WriteArrayElementString);
        }
        else
        {
            il.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
            il.Emit(OpCodes.Ldarg_2);
            il.Emit(OpCodes.Call, GenericArrayHelper(module, api.WriteArrayElementValue, woven));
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
        if (woven.IsStringElement)
        {
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Call, api.WriteArrayStringValue);
        }
        else
        {
            il.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Call, GenericArrayHelper(module, api.WriteArrayValue, woven));
        }

        il.Emit(OpCodes.Ret);
    }

    /// <summary>
    /// Instantiate an open generic array helper (<c>ReadArrayElementValue&lt;T&gt;</c>
    /// and friends) at the field's element type.
    /// </summary>
    private static MethodReference GenericArrayHelper(ModuleDefinition module, MethodReference open, WovenArrayField woven)
    {
        var generic = new GenericInstanceMethod(open);
        generic.GenericArguments.Add(woven.ElementType);
        return generic;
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
            TypeReference elementType, bool isStringElement)
        {
            DeclaringType = declaringType;
            Field = field;
            ElementTag = elementTag;
            ElementType = elementType;
            IsStringElement = isStringElement;
        }

        public TypeDefinition DeclaringType { get; }
        public FieldDefinition Field { get; }

        /// <summary>The dynamic tag of one element (0..12 value, 13 string, 14..16 scalars).</summary>
        public byte ElementTag { get; }

        /// <summary>The imported element type; the generic argument of the value helpers.</summary>
        public TypeReference ElementType { get; }

        /// <summary>Whether the element is a string (routed through the string element helpers).</summary>
        public bool IsStringElement { get; }

        public MethodDefinition Getter { get; set; } = null!;
        public MethodDefinition Setter { get; set; } = null!;
        public MethodDefinition Length { get; set; } = null!;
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
