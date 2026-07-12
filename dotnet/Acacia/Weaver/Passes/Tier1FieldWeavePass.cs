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
/// type tags 0..12/14..16) goes through <c>AcaciaScript.GetScriptFieldBlobSpan()</c> and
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
/// <item><description>lowers proven, non-escaping <c>ldflda</c>/<c>ldelema</c>
/// regions through scratch values with leaf-only writeback, while rejecting true
/// managed-reference escapes, atomic/unsafe uses, and ambiguous control flow.</description></item>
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
public sealed partial class Tier1FieldWeavePass : IWeaverPass
{
    private const string EngineAssemblyName = "Acacia.Engine";
    private const string AcaciaScriptFullName = "Acacia.Engine.AcaciaScript";
    private const string AcaciaReferenceObjectFullName =
        "Acacia.Engine.IAcaciaReferenceObject";
    private const string ManifestTypeFullName = "Acacia.Generated.EcsFieldManifest";
    private const string ManifestConstName = "Json";
    private const string ReservedScriptMetadataPath = "__acacia";
    private const string WovenFieldsAttributeFullName = "Acacia.Engine.AcaciaWovenFieldsAttribute";

    /// <summary>
    /// ECS value type tags occupy 0..12 and 14..16; reference tags sit above: asset
    /// (17) and node/component world references (18). A value field is blob-backed with a
    /// direct unaligned read/write; a reference field is a 16-byte GUID slot that
    /// materializes its target through the typed reference helpers. Both are woven.
    /// </summary>
    private const byte MaxLegacyValueTypeTag = 12;
    private const byte FirstExtendedValueTypeTag = 14;
    private const byte LastExtendedValueTypeTag = 16;
    private const byte AssetRefTypeTag = 17;
    private const byte WorldRefTypeTag = 18;
    private const byte SerializedReferenceRidTypeTag = 20;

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

    /// <summary>A dynamic <c>Dictionary&lt;TKey,TValue&gt;</c> field (kind 3).</summary>
    private const int DynamicDictionaryKind = 3;

    /// <summary>A dynamic <c>HashSet&lt;T&gt;</c> field (kind 4).</summary>
    private const int DynamicSetKind = 4;

    /// <summary>
    /// The largest woven array element tag. An array element is woven when its
    /// dynamic element tag is a fixed unmanaged scalar (0..12, plus sbyte 14,
    /// ushort 15, char 16) or a string (13) — the same scalars a top-level dynamic
    /// string field or a value blob field is woven from. Reference-element arrays
    /// (tags 17/18) are not yet woven.
    /// </summary>
    private const byte MaxDynamicScalarTag = 16;

    /// <summary>
    /// Dynamic collection role tag for a recursively flattened serializable struct.
    /// Its exact leaf order and tags come from the schema-v3 role layout.
    /// </summary>
    private const byte AggregateCollectionTypeTag = 19;

    /// <summary>
    /// The woven-fields attribute tag stamped for a dynamic array field. It is
    /// deliberately outside the fixed-blob tag range (0..12/14..16 values, 17/18 refs) and
    /// distinct from the dynamic-string tag (13), so the metadata readers skip it
    /// when summing fixed blob widths — an array carries no fixed blob slot.
    /// </summary>
    private const byte WovenArrayTableTag = 240;

    /// <summary>
    /// The woven-fields attribute tag stamped for a dynamic <c>List&lt;T&gt;</c>
    /// field. Like the array tag it sits outside the fixed-blob tag range and is
    /// distinct from the dynamic-string (13), aggregate (19), RID (20), and array
    /// (240) tags, so the metadata
    /// readers skip it when summing fixed blob widths — a list carries no fixed
    /// blob slot.
    /// </summary>
    private const byte WovenListTableTag = 241;

    /// <summary>The woven-fields attribute tag for a dynamic dictionary field.</summary>
    private const byte WovenDictionaryTableTag = 242;

    /// <summary>The woven-fields attribute tag for a dynamic set field.</summary>
    private const byte WovenSetTableTag = 243;

    private const string NodeFullName = "Acacia.Engine.Node";
    private const string ComponentFullName = "Acacia.Engine.Component";
    private const string AssetRefOpenTypeName = "Acacia.Engine.AssetRef`1";
    private const string StringFullName = "System.String";
    private const string ScriptStringFieldCacheFullName = "Acacia.Engine.ScriptStringFieldCache";
    private const string AcaciaScriptListOpenTypeName = "Acacia.Engine.AcaciaScriptList`1";
    private const string AcaciaScriptDictionaryOpenTypeName = "Acacia.Engine.AcaciaScriptDictionary`2";
    private const string AcaciaScriptHashSetOpenTypeName = "Acacia.Engine.AcaciaScriptHashSet`1";
    private const string ListOpenTypeFullName = "System.Collections.Generic.List`1";
    private const string ListEnumeratorFullName = "System.Collections.Generic.List`1/Enumerator";
    private const string DictionaryOpenTypeFullName = "System.Collections.Generic.Dictionary`2";
    private const string DictionaryEnumeratorFullName = "System.Collections.Generic.Dictionary`2/Enumerator";
    private const string DictionaryKeyCollectionFullName =
        "System.Collections.Generic.Dictionary`2/KeyCollection";
    private const string DictionaryValueCollectionFullName =
        "System.Collections.Generic.Dictionary`2/ValueCollection";
    private const string DictionaryKeyEnumeratorFullName =
        "System.Collections.Generic.Dictionary`2/KeyCollection/Enumerator";
    private const string DictionaryValueEnumeratorFullName =
        "System.Collections.Generic.Dictionary`2/ValueCollection/Enumerator";
    private const string HashSetOpenTypeFullName = "System.Collections.Generic.HashSet`1";
    private const string HashSetEnumeratorFullName = "System.Collections.Generic.HashSet`1/Enumerator";
    private const string CollectionsMarshalFullName = "System.Runtime.InteropServices.CollectionsMarshal";

    /// <summary>The blob-storage shape of a woven field, driving accessor emission.</summary>
    private enum FieldWeaveKind
    {
        /// <summary>Value tag 0..12 or 14..16: direct <c>Unsafe.ReadUnaligned/WriteUnaligned</c>.</summary>
        Value,

        /// <summary>Asset tag 17: <c>Read/WriteAssetRefField&lt;T&gt;</c>.</summary>
        AssetRef,

        /// <summary>Node world ref (tag 18): <c>ReadNodeRefField&lt;T&gt;</c> / <c>WriteNodeRefField</c>.</summary>
        NodeRef,

        /// <summary>Component world ref (tag 18): <c>ReadComponentRefField&lt;T&gt;</c> / <c>WriteComponentRefField</c>.</summary>
        ComponentRef,

        SerializedReference,

        /// <summary>
        /// Dynamic scalar string (tag 13): native-storage-backed through
        /// <c>ReadStringField</c>/<c>WriteStringField</c> and a per-field
        /// version-stamped cache, with no fixed blob offset.
        /// </summary>
        StringDynamic,
    }

    /// <summary>
    /// How one woven array/list element is marshaled: a fixed-width value, a string,
    /// or a reference kind (16-byte GUID or 8-byte serialized RID). The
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
        SerializedReference,
        Aggregate,
    }

    /// <summary>
    /// Classify a collection element from its dynamic tag and compiled type. Value
    /// and string elements keep the existing scalar path; tags 17/18/20 are reference
    /// elements whose kind and generic argument are re-derived from the element type
    /// (the asset argument of an <c>AssetRef&lt;T&gt;</c>, or the Node/Component type
    /// itself), exactly like <see cref="ClassifyField"/> does for a fixed ref field.
    /// </summary>
    private static (ElementMarshalKind Kind, TypeReference RefTypeArg) ClassifyElement(
        byte elementTag,
        TypeReference elementType,
        FieldReference field,
        ManifestReferenceContract? referenceContract = null)
    {
        if (elementTag == DynamicStringTypeTag)
        {
            return (ElementMarshalKind.String, elementType);
        }

        if (elementTag <= MaxDynamicScalarTag)
        {
            return (ElementMarshalKind.Value, elementType);
        }

        if (elementTag == AggregateCollectionTypeTag)
        {
            return (ElementMarshalKind.Aggregate, elementType);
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

        if (elementTag == SerializedReferenceRidTypeTag)
        {
            ValidateCompiledReferenceContract(
                elementType,
                referenceContract,
                $"dynamic collection field '{field.FullName}'");
            return (ElementMarshalKind.SerializedReference, elementType);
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

    private static void ValidateCompiledReferenceContract(
        TypeReference compiledType,
        ManifestReferenceContract? referenceContract,
        string site)
    {
        TypeDefinition? definition = SafeResolve(compiledType);
        if (referenceContract is null || definition is null || definition.IsValueType ||
            !string.Equals(
                CanonicalCecilTypeName(definition),
                referenceContract.DeclaredType,
                StringComparison.Ordinal))
        {
            throw new WeaverException(
                $"{site} carries serialized-reference RID tag {SerializedReferenceRidTypeTag}, but " +
                $"compiled type '{compiledType.FullName}' does not exactly match manifest contract " +
                $"'{referenceContract?.DeclaredType ?? "<missing>"}'. The generated manifest and " +
                "compiled assembly are out of step; rebuild.");
        }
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

        ParsedManifest manifest = ParseManifest(module, manifestJson);
        List<ManifestType> manifestTypes = manifest.ScriptTypes;
        Dictionary<TypeDefinition, OwnerLayoutMetadata> ownerLayoutMetadata =
            BuildOwnerLayoutMetadata(
                module,
                manifest.ScriptTypes,
                manifest.ReferenceTypes);
        EmbedOwnerLayoutMetadata(
            module,
            manifest.ScriptTypes,
            manifest.ReferenceTypes,
            ownerLayoutMetadata);
        List<ReferenceObjectWeavePlan> referenceObjectPlans =
            BuildReferenceObjectPlans(module, manifest.ReferenceTypes);
        if (manifestTypes.Count == 0 && referenceObjectPlans.Count == 0)
        {
            return false;
        }

        var plan = BuildPlan(context, module, manifestTypes);
        var arrayPlan = BuildArrayPlan(context, module, manifestTypes);
        var listPlan = BuildListPlan(context, module, manifestTypes);
        var dictionaryPlan = BuildDictionaryPlan(context, module, manifestTypes);
        var setPlan = BuildSetPlan(context, module, manifestTypes);
        var aggregatePlan = BuildAggregatePlan(module, manifestTypes);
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

        var allArrayPlans = new Dictionary<FieldDefinition, WovenArrayField>(arrayPlan);
        var allAggregatePlans = new Dictionary<FieldDefinition, WovenAggregateField>(
            aggregatePlan);
        foreach (ReferenceObjectWeavePlan referencePlan in referenceObjectPlans)
        {
            foreach (ReferenceArrayFieldPlan field in referencePlan.Arrays)
            {
                allArrayPlans.TryAdd(field.Woven.Field, field.Woven);
            }
            foreach (WovenAggregateField aggregate in referencePlan.Aggregates)
            {
                allAggregatePlans.TryAdd(aggregate.Field, aggregate);
            }
        }

        ValidateConstructorFieldStores(
            methodsToRewrite,
            plan.Values,
            arrayPlan.Values,
            listPlan.Values,
            dictionaryPlan.Values,
            setPlan.Values,
            aggregatePlan.Values);

        List<AggregateMutationRewrite> aggregateMutationRewrites =
            PlanAggregateMutations(methodsToRewrite, allAggregatePlans);

        // Managed-address lowering must be proven against the pristine compiler
        // IL. The ordinary field/collection rewrites below preserve aggregate
        // stack effects, but they erase the ldflda/ldelema roots and therefore
        // cannot serve as an escape proof after the fact.
        List<ScalarAddressRewrite> scalarAddressRewrites =
            PlanScalarAddressRewrites(methodsToRewrite, plan);
        List<ArrayAddressRewrite> arrayAddressRewrites =
            PlanArrayAddressRewrites(methodsToRewrite, allArrayPlans);
        var referenceScratchPlan = new Dictionary<FieldDefinition, WovenField>();
        foreach (WovenField field in referenceObjectPlans
                     .SelectMany(owner => owner.Fields.Select(item => item.Woven)
                         .Concat(owner.DynamicStrings.Select(item => item.Woven))))
        {
            referenceScratchPlan.TryAdd(field.Field, field);
        }
        List<MethodDefinition> nonConstructorMethods = methodsToRewrite
            .Where(method => !method.IsConstructor || method.IsStatic)
            .ToList();
        List<ScalarAddressRewrite> referenceScratchAddressRewrites =
            PlanScalarAddressRewrites(nonConstructorMethods, referenceScratchPlan);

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

        foreach (WovenDictionaryField woven in dictionaryPlan.Values)
        {
            CreateDictionaryForwarders(module, api, woven);
        }

        foreach (WovenSetField woven in setPlan.Values)
        {
            CreateSetForwarders(module, api, woven);
        }

        foreach (WovenAggregateField woven in aggregatePlan.Values)
        {
            CreateAggregateField(module, api, woven);
        }

        ApplyReferenceAttachmentPlans(module, api, referenceObjectPlans);

        var allListPlans = new Dictionary<FieldDefinition, WovenListField>(listPlan);
        var allDictionaryPlans =
            new Dictionary<FieldDefinition, WovenDictionaryField>(dictionaryPlan);
        var allSetPlans = new Dictionary<FieldDefinition, WovenSetField>(setPlan);
        foreach (ReferenceObjectWeavePlan referencePlan in referenceObjectPlans)
        {
            foreach (ReferenceListFieldPlan field in referencePlan.Lists)
            {
                allListPlans.TryAdd(field.Woven.Field, field.Woven);
            }
            foreach (ReferenceDictionaryFieldPlan field in referencePlan.Dictionaries)
            {
                allDictionaryPlans.TryAdd(field.Woven.Field, field.Woven);
            }
            foreach (ReferenceSetFieldPlan field in referencePlan.Sets)
            {
                allSetPlans.TryAdd(field.Woven.Field, field.Woven);
            }
        }

        // Rewrite array element/length/whole-array access first (it fuses the
        // ldfld+ldelem/stelem/ldlen pairs by stack simulation over the pristine
        // stream), then the List<T> live-view access (also stack-simulated), then the
        // scalar/reference/string field access. The three rewrites touch disjoint
        // fields, and each mutation preserves per-instruction net stack effects, so
        // their order does not affect the others' analysis.
        RewriteArrayFieldAccess(methodsToRewrite, allArrayPlans, arrayAddressRewrites);
        RewriteListFieldAccess(module, api, methodsToRewrite, allListPlans);
        RewriteDictionaryFieldAccess(module, api, methodsToRewrite, allDictionaryPlans);
        RewriteSetFieldAccess(module, api, methodsToRewrite, allSetPlans);
        RewriteFieldAccess(methodsToRewrite, plan, scalarAddressRewrites);
        RewriteReferenceScratchFieldAccess(
            methodsToRewrite,
            referenceScratchPlan,
            referenceScratchAddressRewrites);
        RewriteAggregateFieldAccess(
            module, api, methodsToRewrite, allAggregatePlans, aggregateMutationRewrites);
        List<MethodDefinition> rewrittenAndGeneratedMethods = module.GetTypes()
            .SelectMany(type => type.Methods)
            .Where(method => method.HasBody)
            .ToList();
        ExpandShortBranches(rewrittenAndGeneratedMethods);
        ValidateControlFlowTargets(rewrittenAndGeneratedMethods);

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

        foreach (WovenDictionaryField woven in dictionaryPlan.Values)
        {
            woven.DeclaringType.Fields.Remove(woven.Field);
        }

        foreach (WovenSetField woven in setPlan.Values)
        {
            woven.DeclaringType.Fields.Remove(woven.Field);
        }

        foreach (WovenAggregateField woven in aggregatePlan.Values)
        {
            woven.DeclaringType.Fields.Remove(woven.Field);
        }

        StampWovenFieldAttributes(
            module,
            api,
            ownerLayoutMetadata,
            WovenTableRecords(
                plan.Values,
                arrayPlan.Values,
                listPlan.Values,
                dictionaryPlan.Values,
                setPlan.Values,
                aggregatePlan.Values));
        return true;
    }

    private static void ExpandShortBranches(IEnumerable<MethodDefinition> methods)
    {
        foreach (MethodDefinition method in methods)
        {
            foreach (Instruction instruction in method.Body.Instructions)
            {
                instruction.OpCode = instruction.OpCode.Code switch
                {
                    Code.Br_S => OpCodes.Br,
                    Code.Brfalse_S => OpCodes.Brfalse,
                    Code.Brtrue_S => OpCodes.Brtrue,
                    Code.Beq_S => OpCodes.Beq,
                    Code.Bge_S => OpCodes.Bge,
                    Code.Bge_Un_S => OpCodes.Bge_Un,
                    Code.Bgt_S => OpCodes.Bgt,
                    Code.Bgt_Un_S => OpCodes.Bgt_Un,
                    Code.Ble_S => OpCodes.Ble,
                    Code.Ble_Un_S => OpCodes.Ble_Un,
                    Code.Blt_S => OpCodes.Blt,
                    Code.Blt_Un_S => OpCodes.Blt_Un,
                    Code.Bne_Un_S => OpCodes.Bne_Un,
                    Code.Leave_S => OpCodes.Leave,
                    _ => instruction.OpCode,
                };
            }
        }
    }

    private static void ValidateControlFlowTargets(IEnumerable<MethodDefinition> methods)
    {
        foreach (MethodDefinition method in methods)
        {
            var instructions = new HashSet<Instruction>(method.Body.Instructions);
            foreach (Instruction instruction in method.Body.Instructions)
            {
                if (instruction.Operand is Instruction target && !instructions.Contains(target))
                {
                    throw new WeaverException(
                        $"rewrite produced orphan control-flow target in '{method.FullName}': " +
                        $"IL_{instruction.Offset:x4} {instruction.OpCode.Name} targets removed " +
                        $"IL_{target.Offset:x4} {target.OpCode.Name}.");
                }
                if (instruction.Operand is Instruction[] targets)
                {
                    Instruction? orphan = targets.FirstOrDefault(target => !instructions.Contains(target));
                    if (orphan is not null)
                    {
                        throw new WeaverException(
                            $"rewrite produced orphan switch target in '{method.FullName}': " +
                            $"IL_{instruction.Offset:x4} targets removed IL_{orphan.Offset:x4}.");
                    }
                }
            }
            foreach (ExceptionHandler handler in method.Body.ExceptionHandlers)
            {
                foreach (Instruction? boundary in new[]
                         {
                             handler.TryStart,
                             handler.TryEnd,
                             handler.HandlerStart,
                             handler.HandlerEnd,
                             handler.FilterStart,
                         })
                {
                    if (boundary is not null && !instructions.Contains(boundary))
                    {
                        throw new WeaverException(
                            $"rewrite produced orphan exception-region boundary in '{method.FullName}' " +
                            $"at removed IL_{boundary.Offset:x4} {boundary.OpCode.Name}.");
                    }
                }
            }
        }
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
        IEnumerable<WovenListField> listFields,
        IEnumerable<WovenDictionaryField> dictionaryFields,
        IEnumerable<WovenSetField> setFields,
        IEnumerable<WovenAggregateField> aggregateFields)
    {
        foreach (WovenField woven in scalarFields)
        {
            yield return new WovenTableRecord(
                woven.DeclaringType, woven.FieldId, woven.Field.Name, woven.Offset, woven.Size, woven.Tag);
        }

        foreach (WovenArrayField woven in arrayFields)
        {
            yield return new WovenTableRecord(
                woven.DeclaringType, woven.FieldId, woven.Field.Name, 0, 0, WovenArrayTableTag);
        }

        foreach (WovenListField woven in listFields)
        {
            yield return new WovenTableRecord(
                woven.DeclaringType, woven.FieldId, woven.Field.Name, 0, 0, WovenListTableTag);
        }

        foreach (WovenDictionaryField woven in dictionaryFields)
        {
            yield return new WovenTableRecord(
                woven.DeclaringType, woven.FieldId, woven.Field.Name, 0, 0, WovenDictionaryTableTag);
        }

        foreach (WovenSetField woven in setFields)
        {
            yield return new WovenTableRecord(
                woven.DeclaringType, woven.FieldId, woven.Field.Name, 0, 0, WovenSetTableTag);
        }

        foreach (WovenAggregateField aggregate in aggregateFields)
        {
            foreach (AggregateRootLeaf leaf in aggregate.Leaves)
            {
                if (leaf.FixedField is ManifestField fixedField)
                {
                    yield return new WovenTableRecord(
                        aggregate.DeclaringType,
                        leaf.FieldId,
                        leaf.StorageName,
                        leaf.FixedOffset,
                        fixedField.Size,
                        fixedField.Tag);
                    continue;
                }
                ManifestDynamicField dynamic = leaf.DynamicField!;
                byte tag = dynamic.Kind switch
                {
                    DynamicScalarKind => DynamicStringTypeTag,
                    DynamicArrayKind => WovenArrayTableTag,
                    DynamicListKind => WovenListTableTag,
                    DynamicDictionaryKind => WovenDictionaryTableTag,
                    DynamicSetKind => WovenSetTableTag,
                    _ => throw new WeaverException(
                        $"unsupported aggregate dynamic leaf kind {dynamic.Kind}."),
                };
                yield return new WovenTableRecord(
                    aggregate.DeclaringType, leaf.FieldId, leaf.StorageName, 0, 0, tag);
            }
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

    private static ParsedManifest ParseManifest(ModuleDefinition module, string json)
    {
        using var document = JsonDocument.Parse(json);
        JsonElement root = document.RootElement;
        RequireExactProperties(
            root,
            "ECS field manifest root",
            "schemaVersion",
            "referenceTypes",
            "types");

        int schemaVersion = root.GetProperty("schemaVersion").GetInt32();
        if (schemaVersion != 5)
        {
            throw new WeaverException(
                $"unsupported ECS field manifest schema version {schemaVersion}; the weaver targets " +
                "schema version 5. The source generator and the weaver are out of step.");
        }

        JsonElement typeList = root.GetProperty("types");
        if (typeList.ValueKind != JsonValueKind.Array)
        {
            throw new WeaverException("ECS field manifest property 'types' must be an array.");
        }
        JsonElement referenceTypeList = root.GetProperty("referenceTypes");
        if (referenceTypeList.ValueKind != JsonValueKind.Array)
        {
            throw new WeaverException(
                "ECS field manifest property 'referenceTypes' must be an array.");
        }
        var types = new List<ManifestType>();
        var referenceTypes = new List<ManifestType>();
        var allTypes = new List<ManifestType>();
        var typeNames = new HashSet<string>(StringComparer.Ordinal);
        var referenceContracts = new Dictionary<string, ManifestReferenceContract>(
            StringComparer.Ordinal);
        var ridSites = new List<string>();
        string? previousReferenceType = null;
        IEnumerable<(JsonElement Element, bool IsReferenceType)> typeElements =
            typeList.EnumerateArray()
                .Select(element => (element, false))
                .Concat(referenceTypeList.EnumerateArray().Select(element => (element, true)));
        foreach ((JsonElement typeElement, bool isReferenceType) in typeElements)
        {
            if (isReferenceType)
            {
                RequireExactProperties(
                    typeElement,
                    "ECS reference type",
                    "fullName",
                    "typeId",
                    "typeAliases",
                    "factoryEligible",
                    "fixedFields",
                    "dynamicFields",
                    "aggregateFields");
                JsonElement factoryEligible = typeElement.GetProperty("factoryEligible");
                if (factoryEligible.ValueKind is not JsonValueKind.True)
                {
                    throw new WeaverException(
                        "ECS reference type property 'factoryEligible' must be true.");
                }
            }
            else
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
            }
            string fullName = typeElement.GetProperty("fullName").GetString()
                ?? throw new WeaverException("ECS field manifest type is missing fullName.");
            ValidateTypeFullName(fullName, "ECS field manifest type fullName");
            if (fullName.Length == 0 ||
                typeElement.GetProperty("typeId").ValueKind != JsonValueKind.Number ||
                !typeElement.GetProperty("typeId").TryGetUInt64(out ulong typeId))
            {
                throw new WeaverException(
                    "ECS field manifest type requires nonempty fullName and unsigned 64-bit typeId.");
            }
            if (!typeNames.Add(fullName))
            {
                throw new WeaverException(
                    $"ECS field manifest repeats type '{fullName}'.");
            }
            if (isReferenceType)
            {
                if (previousReferenceType is not null &&
                    string.CompareOrdinal(previousReferenceType, fullName) >= 0)
                {
                    throw new WeaverException(
                        "ECS referenceTypes must be in strict ordinal fullName order.");
                }
                previousReferenceType = fullName;
                ulong expectedTypeId = Acacia.Weaver.XxHash64.Hash(
                    Encoding.UTF8.GetBytes(fullName));
                if (typeId != expectedTypeId)
                {
                    throw new WeaverException(
                        $"ECS reference type '{fullName}' has noncanonical typeId " +
                        $"0x{typeId:X16}; expected xxHash64 0x{expectedTypeId:X16}.");
                }
            }
            IReadOnlyList<string> typeAliases = ReadAliases(
                typeElement,
                "typeAliases",
                fullName,
                $"ECS manifest type '{fullName}'",
                typeName: true);

            var fixedFields = new List<ManifestField>();
            foreach (JsonElement fieldElement in ReadRequiredArray(
                         typeElement, "fixedFields", $"ECS manifest type '{fullName}'").EnumerateArray())
            {
                RequireExactProperties(
                    fieldElement,
                    $"ECS fixed field in {fullName}",
                    "name",
                    "rustType",
                    "memberPath",
                    "size",
                    "align",
                    "typeTag",
                    "hasInitializer",
                    "defaultValue",
                    "aliases",
                    "referenceContract");
                string name = fieldElement.GetProperty("name").GetString()
                    ?? throw new WeaverException($"ECS fixed field in {fullName} is missing name.");
                string rustType = fieldElement.GetProperty("rustType").GetString()
                    ?? throw new WeaverException(
                        $"ECS fixed field '{fullName}.{name}' is missing rustType.");
                IReadOnlyList<string> memberPath = ReadMemberPath(
                    fieldElement, fullName, "fixed field");
                ValidateManifestMemberName(fullName, "fixed field", name, memberPath);
                byte typeTag = ReadByteProperty(
                    fieldElement, "typeTag", $"ECS fixed field '{fullName}.{name}'");
                if (typeTag > WorldRefTypeTag && typeTag != SerializedReferenceRidTypeTag)
                {
                    throw new WeaverException(
                        $"ECS fixed field '{fullName}.{name}' carries unsupported typeTag {typeTag}; " +
                        $"fixed leaves allow tags 0 through {WorldRefTypeTag} or " +
                        $"RID tag {SerializedReferenceRidTypeTag} only.");
                }
                int size = ReadInt32Property(
                    fieldElement, "size", $"ECS fixed field '{fullName}.{name}'");
                int align = ReadInt32Property(
                    fieldElement, "align", $"ECS fixed field '{fullName}.{name}'");
                ManifestReferenceContract? referenceContract = ParseReferenceContract(
                    fieldElement.GetProperty("referenceContract"),
                    typeTag == SerializedReferenceRidTypeTag,
                    referenceContracts,
                    $"ECS fixed field '{fullName}.{name}'");
                JsonElement defaultValue = fieldElement.GetProperty("defaultValue").Clone();
                ValidateReferenceDefault(
                    defaultValue,
                    typeTag == SerializedReferenceRidTypeTag,
                    $"ECS fixed field '{fullName}.{name}'",
                    requireNull: false);
                if (typeTag == SerializedReferenceRidTypeTag)
                {
                    if (rustType != "u64" || size != 8 || align != 8)
                    {
                        throw new WeaverException(
                            $"ECS fixed RID field '{fullName}.{name}' must use rustType 'u64', " +
                            "size 8, and alignment 8.");
                    }
                    ridSites.Add($"{fullName}.{name}");
                }
                fixedFields.Add(new ManifestField(
                    name,
                    memberPath,
                    ReadAliases(
                        fieldElement,
                        "aliases",
                        name,
                        $"ECS fixed field '{fullName}.{name}'",
                        typeName: false),
                    size,
                    align,
                    typeTag,
                    fieldElement.GetProperty("hasInitializer").GetBoolean(),
                    defaultValue,
                    referenceContract));
            }

            var dynamicFields = new List<ManifestDynamicField>();
            foreach (JsonElement fieldElement in ReadRequiredArray(
                         typeElement, "dynamicFields", $"ECS manifest type '{fullName}'").EnumerateArray())
            {
                RequireExactProperties(
                    fieldElement,
                    $"ECS dynamic field in {fullName}",
                    "name",
                    "memberPath",
                    "kind",
                    "valueTag",
                    "elementTag",
                    "keyTag",
                    "hasInitializer",
                    "defaultValue",
                    "aliases",
                    "referenceContract",
                    "elementLayout",
                    "keyLayout",
                    "valueLayout");
                string name = fieldElement.GetProperty("name").GetString()
                    ?? throw new WeaverException($"ECS dynamic field in {fullName} is missing name.");
                IReadOnlyList<string> memberPath = ReadMemberPath(
                    fieldElement, fullName, "dynamic field");
                ValidateManifestMemberName(fullName, "dynamic field", name, memberPath);
                var dynamicField = new ManifestDynamicField(
                    name,
                    memberPath,
                    ReadAliases(
                        fieldElement,
                        "aliases",
                        name,
                        $"ECS dynamic field '{fullName}.{name}'",
                        typeName: false),
                    ReadByteProperty(
                        fieldElement, "kind", $"ECS dynamic field '{fullName}.{name}'"),
                    ReadByteProperty(
                        fieldElement, "valueTag", $"ECS dynamic field '{fullName}.{name}'"),
                    ReadByteProperty(
                        fieldElement, "elementTag", $"ECS dynamic field '{fullName}.{name}'"),
                    ReadByteProperty(
                        fieldElement, "keyTag", $"ECS dynamic field '{fullName}.{name}'"),
                    fieldElement.GetProperty("hasInitializer").GetBoolean(),
                    fieldElement.GetProperty("defaultValue").Clone(),
                    ReadAggregateLayout(
                        fieldElement,
                        "elementLayout",
                        fullName,
                        name,
                        referenceContracts,
                        ridSites),
                    ReadAggregateLayout(
                        fieldElement,
                        "keyLayout",
                        fullName,
                        name,
                        referenceContracts,
                        ridSites),
                    ReadAggregateLayout(
                        fieldElement,
                        "valueLayout",
                        fullName,
                        name,
                        referenceContracts,
                        ridSites),
                    ReferenceContract: null);
                ValidateDynamicLayoutShape(fullName, dynamicField);
                bool directReferenceRole = HasDirectReferenceRole(dynamicField);
                dynamicField = dynamicField with
                {
                    ReferenceContract = ParseReferenceContract(
                        fieldElement.GetProperty("referenceContract"),
                        directReferenceRole,
                        referenceContracts,
                        $"ECS dynamic field '{fullName}.{name}'"),
                };
                if (directReferenceRole)
                {
                    ValidateReferenceDefault(
                        dynamicField.DefaultValue,
                        isReference: true,
                        $"ECS dynamic field '{fullName}.{name}'",
                        requireNull: true);
                    ridSites.Add($"{fullName}.{name}");
                }
                dynamicFields.Add(dynamicField);
            }

            var aggregateFields = new List<ManifestAggregateField>();
            var aggregateNames = new HashSet<string>(StringComparer.Ordinal);
            foreach (JsonElement aggregateElement in
                     ReadRequiredArray(
                         typeElement,
                         "aggregateFields",
                         $"ECS manifest type '{fullName}'").EnumerateArray())
            {
                RequireExactProperties(
                    aggregateElement,
                    $"ECS aggregate field in {fullName}",
                    "name",
                    "memberPath",
                    "aliases",
                    "typeName",
                    "isValueType");
                string name = aggregateElement.GetProperty("name").GetString()
                    ?? throw new WeaverException(
                        $"ECS aggregate field in {fullName} is missing name.");
                IReadOnlyList<string> memberPath = ReadMemberPath(
                    aggregateElement, fullName, "aggregate field");
                ValidateManifestMemberName(fullName, "aggregate field", name, memberPath);
                if (!aggregateNames.Add(name))
                {
                    throw new WeaverException(
                        $"ECS aggregate field '{name}' is duplicated in {fullName}.");
                }
                string typeName = aggregateElement.GetProperty("typeName").GetString()
                    ?? throw new WeaverException(
                        $"ECS aggregate field in {fullName} is missing typeName.");
                if (typeName.Length == 0)
                {
                    throw new WeaverException(
                        $"ECS aggregate field '{name}' in {fullName} has empty typeName.");
                }
                aggregateFields.Add(new ManifestAggregateField(
                    name,
                    memberPath,
                    ReadAliases(
                        aggregateElement,
                        "aliases",
                        name,
                        $"ECS aggregate field '{fullName}.{name}'",
                        typeName: false),
                    typeName,
                    aggregateElement.GetProperty("isValueType").GetBoolean()));
            }

            ValidateStoredAliasPaths(fullName, fixedFields, dynamicFields);
            ValidateAggregateAliasPaths(fullName, aggregateFields);
            var manifestType = new ManifestType(
                fullName,
                typeId,
                typeAliases,
                fixedFields,
                dynamicFields,
                aggregateFields);
            allTypes.Add(manifestType);
            if (isReferenceType)
            {
                referenceTypes.Add(manifestType);
            }
            else
            {
                types.Add(manifestType);
            }
        }

        ValidateTypeAliasIds(allTypes);
        ValidateReferenceTypeUnion(referenceTypes, referenceContracts.Values);
        ValidateReferenceContractsAgainstIl(module, referenceTypes, referenceContracts.Values);

        return new ParsedManifest(types, referenceTypes);
    }

    private static void RequireExactProperties(
        JsonElement element,
        string site,
        params string[] expectedProperties)
    {
        if (element.ValueKind != JsonValueKind.Object)
        {
            throw new WeaverException($"{site} must be a JSON object.");
        }
        var expected = new HashSet<string>(expectedProperties, StringComparer.Ordinal);
        var actual = new HashSet<string>(StringComparer.Ordinal);
        foreach (JsonProperty property in element.EnumerateObject())
        {
            if (!actual.Add(property.Name))
            {
                throw new WeaverException(
                    $"{site} repeats property '{property.Name}'; schema version 5 requires exact, " +
                    "duplicate-free objects.");
            }
            if (!expected.Contains(property.Name))
            {
                throw new WeaverException(
                    $"{site} contains unexpected property '{property.Name}'; schema version 5 " +
                    $"allows exactly: {string.Join(", ", expectedProperties)}.");
            }
        }
        string? missing = expectedProperties.FirstOrDefault(property => !actual.Contains(property));
        if (missing is not null)
        {
            throw new WeaverException($"{site} is missing required property '{missing}'.");
        }
    }

    private static byte ReadByteProperty(
        JsonElement element,
        string propertyName,
        string site)
    {
        JsonElement property = element.GetProperty(propertyName);
        if (property.ValueKind != JsonValueKind.Number ||
            !property.TryGetInt32(out int value) || value is < byte.MinValue or > byte.MaxValue)
        {
            throw new WeaverException(
                $"{site} property '{propertyName}' must be an integer from 0 through 255.");
        }
        return checked((byte)value);
    }

    private static int ReadInt32Property(
        JsonElement element,
        string propertyName,
        string site)
    {
        JsonElement property = element.GetProperty(propertyName);
        if (property.ValueKind != JsonValueKind.Number || !property.TryGetInt32(out int value))
        {
            throw new WeaverException(
                $"{site} property '{propertyName}' must be a signed 32-bit integer.");
        }
        return value;
    }

    private static JsonElement ReadRequiredArray(
        JsonElement element,
        string propertyName,
        string site)
    {
        JsonElement property = element.GetProperty(propertyName);
        if (property.ValueKind != JsonValueKind.Array)
        {
            throw new WeaverException(
                $"{site} property '{propertyName}' must be an array.");
        }
        return property;
    }

    private static IReadOnlyList<string> ReadAliases(
        JsonElement element,
        string propertyName,
        string canonical,
        string site,
        bool typeName)
    {
        JsonElement array = ReadRequiredArray(element, propertyName, site);
        var aliases = new List<string>();
        string? previous = null;
        foreach (JsonElement aliasElement in array.EnumerateArray())
        {
            string? alias = aliasElement.GetString();
            string[]? segments = alias?.Split('.');
            if (string.IsNullOrEmpty(alias) ||
                !string.Equals(alias, alias.Trim(), StringComparison.Ordinal) ||
                segments is null ||
                segments.Any(segment => !IsValidIdentifierSegment(segment)) ||
                typeName && alias.StartsWith("global::", StringComparison.Ordinal))
            {
                throw new WeaverException(
                    $"{site} contains invalid alias '{alias ?? "<null>"}'.");
            }
            if (string.Equals(alias, canonical, StringComparison.Ordinal))
            {
                throw new WeaverException(
                    $"{site} alias '{alias}' equals its canonical name.");
            }
            if (previous is not null && string.CompareOrdinal(previous, alias) >= 0)
            {
                throw new WeaverException(
                    $"{site} aliases must be unique and strictly ordinal-sorted; found " +
                    $"'{previous}' before '{alias}'.");
            }
            aliases.Add(alias);
            previous = alias;
        }
        return aliases;
    }

    private static IReadOnlyList<string> ReadMemberPath(
        JsonElement element, string fullName, string role)
    {
        if (!element.TryGetProperty("memberPath", out JsonElement pathElement) ||
            pathElement.ValueKind != JsonValueKind.Array)
        {
            throw new WeaverException(
                $"ECS {role} in {fullName} is missing memberPath; schema version 5 requires an " +
                "exact CLR member path.");
        }

        var path = new List<string>();
        foreach (JsonElement segmentElement in pathElement.EnumerateArray())
        {
            string? segment = segmentElement.GetString();
            if (string.IsNullOrEmpty(segment) ||
                segment.Contains(".", StringComparison.Ordinal) ||
                !IsValidIdentifierSegment(segment))
            {
                throw new WeaverException(
                    $"ECS {role} in {fullName} contains an empty or dot-qualified memberPath " +
                    "segment; every segment must name exactly one CLR field.");
            }
            path.Add(segment);
        }

        if (path.Count == 0)
        {
            throw new WeaverException(
                $"ECS {role} in {fullName} has an empty memberPath.");
        }
        return path;
    }

    private static bool IsValidIdentifierSegment(string segment)
    {
        if (segment.Length == 0 || !(segment[0] == '_' || char.IsLetter(segment[0])))
            return false;
        for (int index = 1; index < segment.Length; index++)
        {
            char character = segment[index];
            System.Globalization.UnicodeCategory category = char.GetUnicodeCategory(character);
            if (character != '_' &&
                !char.IsLetterOrDigit(character) &&
                category is not System.Globalization.UnicodeCategory.ConnectorPunctuation and
                    not System.Globalization.UnicodeCategory.NonSpacingMark and
                    not System.Globalization.UnicodeCategory.SpacingCombiningMark and
                    not System.Globalization.UnicodeCategory.Format)
            {
                return false;
            }
        }
        return true;
    }

    private static void ValidateTypeFullName(string fullName, string site)
    {
        try
        {
            _ = CanonicalTypeNameParser.Parse(fullName);
        }
        catch (WeaverException)
        {
            throw new WeaverException(
                $"{site} '{fullName}' must be a closed canonical CLR type name.");
        }
    }

    private static void ValidateManifestMemberName(
        string fullName,
        string role,
        string name,
        IReadOnlyList<string> memberPath)
    {
        string expected = string.Join(".", memberPath);
        if (!string.Equals(name, expected, StringComparison.Ordinal))
        {
            throw new WeaverException(
                $"ECS {role} in {fullName} has name '{name}', but schema version 5 requires name " +
                $"to equal its exact memberPath '{expected}'. The generated manifest and compiled " +
                "assembly are out of step; rebuild.");
        }
    }

    private static IReadOnlyList<ManifestLayoutLeaf> ReadAggregateLayout(
        JsonElement fieldElement,
        string propertyName,
        string fullName,
        string fieldName,
        Dictionary<string, ManifestReferenceContract> referenceContracts,
        List<string> ridSites)
    {
        if (!fieldElement.TryGetProperty(propertyName, out JsonElement layoutElement) ||
            layoutElement.ValueKind != JsonValueKind.Array)
        {
            throw new WeaverException(
                $"ECS dynamic field in {fullName} is missing {propertyName}; schema version 5 requires " +
                "all aggregate role layouts to be explicit arrays.");
        }

        var layout = new List<ManifestLayoutLeaf>();
        foreach (JsonElement leafElement in layoutElement.EnumerateArray())
        {
            RequireExactProperties(
                leafElement,
                $"ECS {propertyName} leaf in {fullName}",
                "path",
                "tag",
                "aliases",
                "referenceContract");
            string pathText = leafElement.GetProperty("path").GetString()
                ?? throw new WeaverException(
                    $"ECS {propertyName} leaf in {fullName} is missing path.");
            string[] path = pathText.Split('.');
            if (path.Length == 0 || path.Any(string.IsNullOrEmpty))
            {
                throw new WeaverException(
                    $"ECS {propertyName} leaf in {fullName} has invalid dotted path '{pathText}'.");
            }
            byte tag = ReadByteProperty(
                leafElement,
                "tag",
                $"ECS {propertyName} leaf '{pathText}' in {fullName}");
            if (tag > SerializedReferenceRidTypeTag || tag == AggregateCollectionTypeTag)
            {
                throw new WeaverException(
                    $"ECS {propertyName} leaf '{pathText}' in {fullName} carries unsupported tag " +
                    $"{tag}; aggregate layout leaves allow tags 0 through {WorldRefTypeTag} or " +
                    $"RID tag {SerializedReferenceRidTypeTag} only.");
            }
            ManifestReferenceContract? referenceContract = ParseReferenceContract(
                leafElement.GetProperty("referenceContract"),
                tag == SerializedReferenceRidTypeTag,
                referenceContracts,
                $"ECS {propertyName} leaf '{pathText}' in {fullName}");
            if (tag == SerializedReferenceRidTypeTag)
            {
                ridSites.Add($"{fullName}.{fieldName}:{propertyName}:{pathText}");
            }
            layout.Add(new ManifestLayoutLeaf(
                path,
                tag,
                ReadAliases(
                    leafElement,
                    "aliases",
                    pathText,
                    $"ECS {propertyName} leaf '{pathText}' in {fullName}",
                    typeName: false),
                referenceContract));
        }
        ValidateAggregateLayoutPaths(layout, propertyName, fullName);
        return layout;
    }

    private static void ValidateAggregateLayoutPaths(
        IReadOnlyList<ManifestLayoutLeaf> layout,
        string propertyName,
        string fullName)
    {
        ValidateAcceptedPaths(
            layout.SelectMany(leaf =>
                new[] { string.Join(".", leaf.Path) }.Concat(leaf.Aliases)
                    .Select(path => (Path: path, Owner: string.Join(".", leaf.Path)))),
            $"ECS {propertyName} in {fullName}",
            rejectPrefixes: true);
    }

    private static ManifestReferenceContract? ParseReferenceContract(
        JsonElement element,
        bool required,
        Dictionary<string, ManifestReferenceContract> registry,
        string site)
    {
        if (!required)
        {
            if (element.ValueKind != JsonValueKind.Null)
            {
                throw new WeaverException(
                    $"{site} non-RID role requires a null referenceContract.");
            }
            return null;
        }
        if (element.ValueKind != JsonValueKind.Object)
        {
            throw new WeaverException(
                $"{site} RID role requires a referenceContract object.");
        }

        RequireExactProperties(
            element,
            $"{site} referenceContract",
            "declaredType",
            "implementers");
        string declaredType = element.GetProperty("declaredType").GetString()
            ?? throw new WeaverException(
                $"{site} referenceContract is missing declaredType.");
        ValidateTypeFullName(declaredType, $"{site} referenceContract declaredType");
        JsonElement implementerElements = element.GetProperty("implementers");
        if (implementerElements.ValueKind != JsonValueKind.Array)
        {
            throw new WeaverException(
                $"{site} referenceContract implementers must be an array.");
        }

        var implementers = new List<ManifestReferenceImplementer>();
        var ids = new HashSet<ulong>();
        string? previousFullName = null;
        foreach (JsonElement implementerElement in implementerElements.EnumerateArray())
        {
            RequireExactProperties(
                implementerElement,
                $"{site} reference implementer",
                "fullName",
                "typeId");
            string fullName = implementerElement.GetProperty("fullName").GetString()
                ?? throw new WeaverException(
                    $"{site} reference implementer is missing fullName.");
            ValidateTypeFullName(fullName, $"{site} reference implementer fullName");
            if (previousFullName is not null &&
                string.CompareOrdinal(previousFullName, fullName) >= 0)
            {
                throw new WeaverException(
                    $"{site} reference implementers must be in strict ordinal fullName order.");
            }
            previousFullName = fullName;
            JsonElement typeIdElement = implementerElement.GetProperty("typeId");
            if (typeIdElement.ValueKind != JsonValueKind.Number ||
                !typeIdElement.TryGetUInt64(out ulong typeId))
            {
                throw new WeaverException(
                    $"{site} reference implementer '{fullName}' requires an unsigned 64-bit typeId.");
            }
            ulong expectedTypeId = Acacia.Weaver.XxHash64.Hash(Encoding.UTF8.GetBytes(fullName));
            if (typeId != expectedTypeId)
            {
                throw new WeaverException(
                    $"{site} reference implementer '{fullName}' has noncanonical typeId " +
                    $"0x{typeId:X16}; expected xxHash64 0x{expectedTypeId:X16}.");
            }
            if (!ids.Add(typeId))
            {
                throw new WeaverException(
                    $"{site} repeats reference implementer typeId 0x{typeId:X16}.");
            }
            implementers.Add(new ManifestReferenceImplementer(fullName, typeId));
        }

        var contract = new ManifestReferenceContract(declaredType, implementers);
        if (registry.TryGetValue(declaredType, out ManifestReferenceContract? existing))
        {
            bool same = existing.Implementers.Count == implementers.Count &&
                existing.Implementers.Zip(implementers).All(pair =>
                    pair.First.FullName == pair.Second.FullName &&
                    pair.First.TypeId == pair.Second.TypeId);
            if (!same)
            {
                throw new WeaverException(
                    $"reference contract '{declaredType}' has inconsistent implementer sets.");
            }
            return existing;
        }
        registry.Add(declaredType, contract);
        return contract;
    }

    private static void ValidateReferenceDefault(
        JsonElement value,
        bool isReference,
        string site,
        bool requireNull)
    {
        if (!isReference)
        {
            return;
        }
        bool isZero = value.ValueKind == JsonValueKind.Number &&
            value.TryGetUInt64(out ulong number) && number == 0;
        if (value.ValueKind != JsonValueKind.Null && (requireNull || !isZero))
        {
            throw new WeaverException(
                $"{site} reference declaration default must be null.");
        }
    }

    private static bool HasDirectReferenceRole(ManifestDynamicField field) => field.Kind switch
    {
        DynamicArrayKind or DynamicListKind or DynamicSetKind =>
            field.ElementTag == SerializedReferenceRidTypeTag,
        DynamicDictionaryKind => field.ValueTag == SerializedReferenceRidTypeTag,
        _ => false,
    };

    private static bool ContainsSerializedReferenceRole(ManifestDynamicField field) =>
        HasDirectReferenceRole(field) ||
        field.ElementLayout.Any(leaf => leaf.Tag == SerializedReferenceRidTypeTag) ||
        field.KeyLayout.Any(leaf => leaf.Tag == SerializedReferenceRidTypeTag) ||
        field.ValueLayout.Any(leaf => leaf.Tag == SerializedReferenceRidTypeTag);

    private static void ValidateReferenceTypeUnion(
        IReadOnlyList<ManifestType> referenceTypes,
        IEnumerable<ManifestReferenceContract> contracts)
    {
        var expected = contracts
            .SelectMany(contract => contract.Implementers)
            .Select(implementer => (implementer.FullName, implementer.TypeId))
            .ToHashSet();
        var actual = referenceTypes
            .Select(type => (type.FullName, type.TypeId))
            .ToHashSet();
        if (!expected.SetEquals(actual))
        {
            string expectedText = string.Join(
                ", ",
                expected.OrderBy(item => item.FullName, StringComparer.Ordinal)
                    .Select(item => item.FullName));
            string actualText = string.Join(
                ", ",
                actual.OrderBy(item => item.FullName, StringComparer.Ordinal)
                    .Select(item => item.FullName));
            throw new WeaverException(
                "ECS referenceTypes must exactly match the reference-contract implementer union; " +
                $"expected [{expectedText}], actual [{actualText}].");
        }
    }

    private static void ValidateReferenceContractsAgainstIl(
        ModuleDefinition module,
        IReadOnlyList<ManifestType> referenceTypes,
        IEnumerable<ManifestReferenceContract> contracts)
    {
        var localTypes = new Dictionary<string, ResolvedManifestType>(StringComparer.Ordinal);

        foreach (ManifestType referenceType in referenceTypes)
        {
            ResolvedManifestType implementation = ResolveManifestType(
                module,
                referenceType.FullName);
            if (implementation.Definition.Module != module)
            {
                throw new WeaverException(
                    $"ECS reference type '{referenceType.FullName}' is not defined in assembly " +
                    $"'{module.Assembly.Name.Name}'; a local factory/layout cannot be emitted.");
            }
            localTypes.Add(referenceType.FullName, implementation);
            ValidateReferenceImplementationShape(implementation, referenceType.FullName);
        }

        foreach (ManifestReferenceContract contract in contracts
                     .OrderBy(contract => contract.DeclaredType, StringComparer.Ordinal))
        {
            ResolvedManifestType declared = ResolveManifestType(module, contract.DeclaredType);
            if ((!declared.Definition.IsInterface && !declared.Definition.IsClass) ||
                declared.Definition.IsValueType)
            {
                throw new WeaverException(
                    $"reference contract '{contract.DeclaredType}' resolves to " +
                    $"'{declared.ClosedType.FullName}', " +
                    "which is neither a class nor an interface.");
            }

            foreach (ManifestReferenceImplementer listed in contract.Implementers)
            {
                ResolvedManifestType implementation = localTypes[listed.FullName];
                if (!IsIlAssignableTo(implementation.ClosedType, declared.ClosedType))
                {
                    throw new WeaverException(
                        $"reference contract '{contract.DeclaredType}' lists implementation " +
                        $"'{listed.FullName}', but the shipped IL type is not assignable to the " +
                        "declared contract.");
                }
            }
        }
    }

    private static void ValidateReferenceImplementationShape(
        ResolvedManifestType implementation,
        string manifestFullName)
    {
        TypeDefinition definition = implementation.Definition;
        if (!definition.IsClass || definition.IsValueType || definition.IsInterface)
        {
            throw new WeaverException(
                $"reference implementation '{manifestFullName}' must be a class in shipped IL.");
        }
        if (definition.IsAbstract)
        {
            throw new WeaverException(
                $"reference implementation '{manifestFullName}' must be concrete in shipped IL.");
        }
        if (ContainsOpenCecilType(implementation.ClosedType))
        {
            throw new WeaverException(
                $"reference implementation '{manifestFullName}' contains open or unbound generic arguments in shipped IL.");
        }
        if (!definition.IsSerializable)
        {
            throw new WeaverException(
                $"reference implementation '{manifestFullName}' is not [Serializable] in shipped IL.");
        }
        if (!IsFactoryAccessibleType(definition))
        {
            throw new WeaverException(
                $"reference implementation '{manifestFullName}' is not accessible to its generated factory.");
        }
        bool hasFactoryConstructor = definition.Methods.Any(method =>
            method.IsConstructor &&
            !method.IsStatic &&
            method.Parameters.Count == 0 &&
            (method.IsPublic || method.IsAssembly || method.IsFamilyOrAssembly));
        if (!hasFactoryConstructor)
        {
            throw new WeaverException(
                $"reference implementation '{manifestFullName}' has no parameterless constructor " +
                "accessible to its generated factory.");
        }
        if (DerivesFromFullName(definition, ComponentFullName) ||
            DerivesFromFullName(definition, AcaciaScriptFullName))
        {
            throw new WeaverException(
                $"reference implementation '{manifestFullName}' cannot derive from Component or AcaciaScript.");
        }
        if (ImplementsInterfaceFullName(definition, AcaciaReferenceObjectFullName))
        {
            throw new WeaverException(
                $"reference implementation '{manifestFullName}' already implements " +
                $"{AcaciaReferenceObjectFullName}; that runtime attachment contract is Weaver-owned " +
                "and cannot be authored by game code.");
        }
    }

    private static ResolvedManifestType ResolveManifestType(
        ModuleDefinition module,
        string fullName)
    {
        CanonicalTypeName syntax = CanonicalTypeNameParser.Parse(fullName);
        TypeReference? intrinsic = syntax.DefinitionName switch
        {
            "System.Boolean" => module.TypeSystem.Boolean,
            "System.Byte" => module.TypeSystem.Byte,
            "System.SByte" => module.TypeSystem.SByte,
            "System.Char" => module.TypeSystem.Char,
            "System.Int16" => module.TypeSystem.Int16,
            "System.UInt16" => module.TypeSystem.UInt16,
            "System.Int32" => module.TypeSystem.Int32,
            "System.UInt32" => module.TypeSystem.UInt32,
            "System.Int64" => module.TypeSystem.Int64,
            "System.UInt64" => module.TypeSystem.UInt64,
            "System.Single" => module.TypeSystem.Single,
            "System.Double" => module.TypeSystem.Double,
            "System.String" => module.TypeSystem.String,
            "System.Object" => module.TypeSystem.Object,
            _ => null,
        };
        if (intrinsic is not null && syntax.TypeArguments.Count == 0)
        {
            TypeDefinition definition = intrinsic.Resolve() ?? throw new WeaverException(
                $"intrinsic canonical type '{fullName}' cannot be resolved from the shipped IL.");
            return new ResolvedManifestType(definition, module.ImportReference(intrinsic));
        }
        var modules = new List<ModuleDefinition> { module };
        foreach (AssemblyNameReference reference in module.AssemblyReferences)
        {
            try
            {
                modules.Add(module.AssemblyResolver.Resolve(reference).MainModule);
            }
            catch (AssemblyResolutionException)
            {
                continue;
            }
        }

        ResolvedManifestType? found = null;
        foreach (ModuleDefinition candidateModule in modules)
        {
            TypeDefinition? definition = candidateModule.GetTypes().FirstOrDefault(type =>
                string.Equals(
                    CanonicalCecilDefinitionName(type),
                    syntax.DefinitionName,
                    StringComparison.Ordinal) &&
                TotalGenericArity(type) == syntax.TypeArguments.Count);
            if (definition is null)
                continue;
            TypeReference closed = CloseManifestType(module, definition, syntax.TypeArguments);
            var candidate = new ResolvedManifestType(definition, closed);
            if (found is not null &&
                found.Definition.Module.Assembly.FullName != definition.Module.Assembly.FullName)
            {
                throw new WeaverException(
                    $"reference contract type '{fullName}' is ambiguous between assemblies " +
                    $"'{found.Definition.Module.Assembly.Name.Name}' and " +
                    $"'{definition.Module.Assembly.Name.Name}'.");
            }
            found = candidate;
        }

        return found ?? throw new WeaverException(
            $"reference contract type '{fullName}' is absent from the shipped IL and its references.");
    }

    private static TypeDefinition ResolveLocalManifestTypeDefinition(
        ModuleDefinition module,
        string fullName)
    {
        ResolvedManifestType resolved = ResolveManifestType(module, fullName);
        if (resolved.Definition.Module != module)
        {
            throw new WeaverException(
                $"ECS reference type '{fullName}' is not local to assembly " +
                $"'{module.Assembly.Name.Name}'.");
        }
        return resolved.Definition;
    }

    private static TypeReference CloseManifestType(
        ModuleDefinition targetModule,
        TypeDefinition definition,
        IReadOnlyList<CanonicalTypeName> arguments)
    {
        TypeReference imported = definition.Module == targetModule
            ? definition
            : targetModule.ImportReference(definition);
        if (arguments.Count == 0)
            return imported;
        if (TotalGenericArity(definition) != arguments.Count)
        {
            throw new WeaverException(
                $"canonical generic type '{definition.FullName}' has mismatched arity.");
        }
        var instance = new GenericInstanceType(imported);
        foreach (CanonicalTypeName argument in arguments)
        {
            ResolvedManifestType resolved = ResolveManifestType(
                targetModule,
                argument.ToString());
            TypeReference value = resolved.ClosedType;
            for (int rank = 0; rank < argument.ArrayDepth; rank++)
                value = new ArrayType(value);
            instance.GenericArguments.Add(value);
        }
        return instance;
    }

    private static string CanonicalCecilTypeName(TypeDefinition type) =>
        type.FullName.Replace('/', '.');

    private static string CanonicalCecilDefinitionName(TypeDefinition type)
    {
        string name = type.FullName.Replace('/', '.');
        int tick;
        while ((tick = name.IndexOf('`')) >= 0)
        {
            int end = tick + 1;
            while (end < name.Length && char.IsDigit(name[end]))
                end++;
            name = name.Remove(tick, end - tick);
        }
        return name;
    }

    private static int TotalGenericArity(TypeDefinition type)
        => type.GenericParameters.Count;

    private static bool ContainsOpenCecilType(TypeReference type)
    {
        if (type is GenericParameter)
            return true;
        if (type is ArrayType array)
            return ContainsOpenCecilType(array.ElementType);
        if (type is GenericInstanceType instance)
            return instance.GenericArguments.Any(ContainsOpenCecilType);
        TypeDefinition? definition = SafeResolve(type);
        return definition is not null && definition.HasGenericParameters;
    }

    private sealed record ResolvedManifestType(
        TypeDefinition Definition,
        TypeReference ClosedType);

    private sealed record CanonicalTypeName(
        string DefinitionName,
        IReadOnlyList<CanonicalTypeName> TypeArguments,
        int ArrayDepth,
        string Text)
    {
        public override string ToString() => Text;
    }

    private sealed class CanonicalTypeNameParser
    {
        private readonly string _text;
        private int _index;

        private CanonicalTypeNameParser(string text)
        {
            _text = text;
        }

        internal static CanonicalTypeName Parse(string text)
        {
            if (string.IsNullOrWhiteSpace(text))
                throw new WeaverException("canonical type name is empty");
            var parser = new CanonicalTypeNameParser(text);
            CanonicalTypeName result = parser.ParseType();
            if (parser._index != text.Length)
                parser.Invalid();
            return result;
        }

        private CanonicalTypeName ParseType()
        {
            int start = _index;
            var segments = new List<string>();
            var arguments = new List<CanonicalTypeName>();
            ParseSegment(segments, arguments);
            while (Take('.'))
                ParseSegment(segments, arguments);
            int arrayDepth = 0;
            while (Take('['))
            {
                if (!Take(']'))
                    Invalid();
                arrayDepth++;
            }
            return new CanonicalTypeName(
                string.Join(".", segments),
                arguments,
                arrayDepth,
                _text.Substring(start, _index - start));
        }

        private void ParseSegment(
            List<string> segments,
            List<CanonicalTypeName> arguments)
        {
            int start = _index;
            if (_index >= _text.Length ||
                !(_text[_index] == '_' || char.IsLetter(_text[_index])))
            {
                Invalid();
            }
            _index++;
            while (_index < _text.Length)
            {
                char character = _text[_index];
                System.Globalization.UnicodeCategory category =
                    char.GetUnicodeCategory(character);
                if (character != '_' &&
                    !char.IsLetterOrDigit(character) &&
                    category is not System.Globalization.UnicodeCategory.ConnectorPunctuation and
                        not System.Globalization.UnicodeCategory.NonSpacingMark and
                        not System.Globalization.UnicodeCategory.SpacingCombiningMark and
                        not System.Globalization.UnicodeCategory.Format)
                {
                    break;
                }
                _index++;
            }
            string segment = _text.Substring(start, _index - start);
            if (!IsValidIdentifierSegment(segment))
                Invalid();
            segments.Add(segment);
            if (!Take('<'))
                return;
            arguments.Add(ParseType());
            while (Take(','))
                arguments.Add(ParseType());
            if (!Take('>'))
                Invalid();
        }

        private bool Take(char expected)
        {
            if (_index >= _text.Length || _text[_index] != expected)
                return false;
            _index++;
            return true;
        }

        private void Invalid() => throw new WeaverException(
            $"invalid canonical type name '{_text}' at offset {_index}");
    }

    private static bool HasGenericTypeContext(TypeDefinition type)
    {
        for (TypeDefinition? current = type; current is not null; current = current.DeclaringType)
        {
            if (current.HasGenericParameters)
            {
                return true;
            }
        }
        return false;
    }

    private static bool IsFactoryAccessibleType(TypeDefinition type)
    {
        for (TypeDefinition? current = type; current is not null; current = current.DeclaringType)
        {
            if (!current.IsNested)
            {
                continue;
            }
            if (!current.IsNestedPublic &&
                !current.IsNestedAssembly &&
                !current.IsNestedFamilyOrAssembly)
            {
                return false;
            }
        }
        return true;
    }

    private static bool DerivesFromFullName(TypeDefinition type, string baseFullName)
    {
        for (TypeDefinition? current = type; current is not null; current = SafeResolve(current.BaseType))
        {
            if (string.Equals(current.FullName, baseFullName, StringComparison.Ordinal))
            {
                return true;
            }
        }
        return false;
    }

    private static bool IsIlAssignableTo(TypeReference implementation, TypeReference declared)
    {
        string declaredName = CanonicalClosedCecilTypeName(declared);
        var pending = new Queue<TypeReference>();
        var visited = new HashSet<string>(StringComparer.Ordinal);
        pending.Enqueue(implementation);
        while (pending.Count > 0)
        {
            TypeReference current = pending.Dequeue();
            string currentName = CanonicalClosedCecilTypeName(current);
            if (!visited.Add(currentName))
                continue;
            if (string.Equals(currentName, declaredName, StringComparison.Ordinal))
                return true;
            TypeDefinition? definition = SafeResolve(current);
            if (definition is null)
                continue;
            GenericInstanceType? context = current as GenericInstanceType;
            foreach (InterfaceImplementation @interface in definition.Interfaces)
                pending.Enqueue(InflateTypeReference(@interface.InterfaceType, context));
            if (definition.BaseType is not null)
                pending.Enqueue(InflateTypeReference(definition.BaseType, context));
        }
        return false;
    }

    private static TypeReference InflateTypeReference(
        TypeReference type,
        GenericInstanceType? context)
    {
        if (type is GenericParameter parameter &&
            parameter.Type == GenericParameterType.Type &&
            context is not null &&
            parameter.Position < context.GenericArguments.Count)
        {
            return context.GenericArguments[parameter.Position];
        }
        if (type is ArrayType array)
            return new ArrayType(InflateTypeReference(array.ElementType, context), array.Rank);
        if (type is GenericInstanceType instance)
        {
            var inflated = new GenericInstanceType(instance.ElementType);
            foreach (TypeReference argument in instance.GenericArguments)
                inflated.GenericArguments.Add(InflateTypeReference(argument, context));
            return inflated;
        }
        return type;
    }

    private static string CanonicalClosedCecilTypeName(TypeReference type)
    {
        if (type is ArrayType array)
            return CanonicalClosedCecilTypeName(array.ElementType) + "[]";
        if (type is GenericParameter parameter)
            return parameter.Name;
        if (type is GenericInstanceType instance)
        {
            TypeDefinition? definition = SafeResolve(instance.ElementType);
            string baseName = definition is null
                ? StripCecilGenericArity(instance.ElementType.FullName.Replace('/', '.'))
                : CanonicalCecilDefinitionName(definition);
            return baseName + "<" + string.Join(",", instance.GenericArguments
                .Select(CanonicalClosedCecilTypeName)) + ">";
        }
        TypeDefinition? resolved = SafeResolve(type);
        return resolved is null
            ? StripCecilGenericArity(type.FullName.Replace('/', '.'))
            : CanonicalCecilDefinitionName(resolved);
    }

    private static string StripCecilGenericArity(string name)
    {
        int tick;
        while ((tick = name.IndexOf('`')) >= 0)
        {
            int end = tick + 1;
            while (end < name.Length && char.IsDigit(name[end]))
                end++;
            name = name.Remove(tick, end - tick);
        }
        return name;
    }

    private static bool ImplementsInterfaceFullName(TypeDefinition type, string interfaceFullName)
    {
        for (TypeDefinition? current = type; current is not null; current = SafeResolve(current.BaseType))
        {
            if (current.Interfaces.Any(@interface =>
                    InterfaceExtends(
                        @interface.InterfaceType,
                        interfaceFullName,
                        new HashSet<string>(StringComparer.Ordinal))))
            {
                return true;
            }
        }
        return false;
    }

    private static bool InterfaceExtends(
        TypeReference candidate,
        string targetFullName,
        HashSet<string> visited)
    {
        string candidateName = candidate.FullName;
        if (string.Equals(candidateName, targetFullName, StringComparison.Ordinal))
        {
            return true;
        }
        if (!visited.Add(candidateName))
        {
            return false;
        }
        TypeDefinition? definition = SafeResolve(candidate);
        return definition is not null && definition.Interfaces.Any(@interface =>
            InterfaceExtends(@interface.InterfaceType, targetFullName, visited));
    }

    private static void ValidateStoredAliasPaths(
        string fullName,
        IReadOnlyList<ManifestField> fixedFields,
        IReadOnlyList<ManifestDynamicField> dynamicFields)
    {
        (string Path, string Owner)[] paths = fixedFields.SelectMany(field =>
                    new[] { field.Name }.Concat(field.Aliases)
                        .Select(path => (Path: path, Owner: field.Name)))
                .Concat(dynamicFields.SelectMany(field =>
                    new[] { field.Name }.Concat(field.Aliases)
                        .Select(path => (Path: path, Owner: field.Name))))
                .ToArray();
        string? reserved = paths
            .Select(candidate => candidate.Path)
            .FirstOrDefault(UsesReservedScriptMetadataPath);
        if (reserved is not null)
        {
            throw new WeaverException(
                $"ECS stored fields in {fullName} contain accepted path '{reserved}' in the " +
                $"reserved script metadata namespace '{ReservedScriptMetadataPath}'.");
        }
        ValidateAcceptedPaths(
            paths,
            $"ECS stored fields in {fullName}",
            rejectPrefixes: true);
    }

    private static bool UsesReservedScriptMetadataPath(string path)
        => string.Equals(path, ReservedScriptMetadataPath, StringComparison.Ordinal) ||
           path.StartsWith(ReservedScriptMetadataPath + ".", StringComparison.Ordinal);

    private static void ValidateAggregateAliasPaths(
        string fullName,
        IReadOnlyList<ManifestAggregateField> aggregateFields)
    {
        ValidateAcceptedPaths(
            aggregateFields.SelectMany(field =>
                new[] { field.Name }.Concat(field.Aliases)
                    .Select(path => (Path: path, Owner: field.Name))),
            $"ECS aggregate fields in {fullName}",
            rejectPrefixes: false);
    }

    private static void ValidateAcceptedPaths(
        IEnumerable<(string Path, string Owner)> candidates,
        string site,
        bool rejectPrefixes)
    {
        (string Path, string Owner)[] paths = candidates
            .OrderBy(candidate => candidate.Path, StringComparer.Ordinal)
            .ThenBy(candidate => candidate.Owner, StringComparer.Ordinal)
            .ToArray();
        for (int leftIndex = 0; leftIndex < paths.Length; leftIndex++)
        {
            for (int rightIndex = leftIndex + 1; rightIndex < paths.Length; rightIndex++)
            {
                bool equal = string.Equals(
                    paths[leftIndex].Path,
                    paths[rightIndex].Path,
                    StringComparison.Ordinal);
                bool prefix = rejectPrefixes &&
                    (paths[leftIndex].Path.StartsWith(
                         paths[rightIndex].Path + ".",
                         StringComparison.Ordinal) ||
                     paths[rightIndex].Path.StartsWith(
                         paths[leftIndex].Path + ".",
                         StringComparison.Ordinal));
                if (equal || prefix)
                {
                    throw new WeaverException(
                        $"{site} contains duplicate or prefix-conflicting accepted paths " +
                        $"'{paths[leftIndex].Path}' ({paths[leftIndex].Owner}) and " +
                        $"'{paths[rightIndex].Path}' ({paths[rightIndex].Owner}).");
                }
            }
        }
    }

    private static void ValidateTypeAliasIds(IReadOnlyList<ManifestType> types)
    {
        var owners = new Dictionary<ulong, string>();
        foreach (ManifestType type in types.OrderBy(type => type.FullName, StringComparer.Ordinal))
        {
            Add(type.TypeId, type.FullName);
            foreach (string alias in type.TypeAliases)
            {
                Add(
                    Acacia.Weaver.XxHash64.Hash(Encoding.UTF8.GetBytes(alias)),
                    $"alias '{alias}' for {type.FullName}");
            }
        }

        void Add(ulong typeId, string owner)
        {
            if (owners.TryGetValue(typeId, out string? previous))
            {
                throw new WeaverException(
                    $"ECS manifest type ID 0x{typeId:X16} is claimed by both {previous} and {owner}.");
            }
            owners.Add(typeId, owner);
        }
    }

    private static void ValidateDynamicLayoutShape(
        string fullName, ManifestDynamicField field)
    {
        bool invalidShape = field.Kind switch
        {
            DynamicScalarKind => field.ElementLayout.Count != 0 ||
                                 field.KeyLayout.Count != 0 || field.ValueLayout.Count != 0,
            DynamicArrayKind or DynamicListKind or DynamicSetKind =>
                field.KeyLayout.Count != 0 || field.ValueLayout.Count != 0,
            DynamicDictionaryKind => field.ElementLayout.Count != 0,
            _ => true,
        };
        if (invalidShape)
        {
            throw new WeaverException(
                $"ECS dynamic field '{fullName}.{field.Name}' has aggregate layout metadata in a role " +
                $"that is invalid for dynamic kind {field.Kind}.");
        }

        string site = $"ECS dynamic field '{fullName}.{field.Name}'";
        switch (field.Kind)
        {
            case DynamicScalarKind:
                ValidateUnusedAggregateRole(
                    site, "element", field.ElementTag, field.ElementLayout);
                ValidateUnusedAggregateRole(site, "key", field.KeyTag, field.KeyLayout);
                if (field.ValueTag == AggregateCollectionTypeTag)
                {
                    throw new WeaverException(
                        $"{site} scalar kind cannot use aggregate value tag " +
                        $"{AggregateCollectionTypeTag}.");
                }
                if (field.ValueTag == SerializedReferenceRidTypeTag)
                {
                    throw new WeaverException(
                        $"{site} scalar kind cannot use reference RID value tag " +
                        $"{SerializedReferenceRidTypeTag}; direct [Reference] fields are fixed RID slots.");
                }
                ValidateAggregateRoleLayoutTag(site, "value", field.ValueTag, field.ValueLayout);
                break;

            case DynamicArrayKind:
            case DynamicListKind:
            case DynamicSetKind:
                ValidateAggregateRoleLayoutTag(
                    site, "element", field.ElementTag, field.ElementLayout);
                ValidateUnusedAggregateRole(site, "key", field.KeyTag, field.KeyLayout);
                ValidateUnusedAggregateRole(site, "value", field.ValueTag, field.ValueLayout);
                break;

            case DynamicDictionaryKind:
                ValidateUnusedAggregateRole(
                    site, "element", field.ElementTag, field.ElementLayout);
                if (field.KeyTag is AssetRefTypeTag or WorldRefTypeTag or SerializedReferenceRidTypeTag)
                {
                    throw new WeaverException(
                        $"{site} cannot use direct reference dictionary key tag {field.KeyTag}.");
                }
                if (field.KeyLayout.Any(leaf => leaf.Tag == SerializedReferenceRidTypeTag))
                {
                    throw new WeaverException(
                        $"{site} cannot contain reference RID leaves in a dictionary key layout.");
                }
                ValidateAggregateRoleLayoutTag(site, "key", field.KeyTag, field.KeyLayout);
                ValidateAggregateRoleLayoutTag(site, "value", field.ValueTag, field.ValueLayout);
                break;

            default:
                throw new WeaverException(
                    $"{site} carries unsupported dynamic kind {field.Kind}; expected 0 through 4.");
        }
    }

    private static void ValidateAggregateRoleLayoutTag(
        string site,
        string role,
        byte tag,
        IReadOnlyList<ManifestLayoutLeaf> layout)
    {
        if (tag > SerializedReferenceRidTypeTag)
        {
            throw new WeaverException($"{site} uses unsupported {role} tag {tag}.");
        }
        if (tag == AggregateCollectionTypeTag && layout.Count == 0)
        {
            throw new WeaverException(
                $"{site} marks its {role} as aggregate tag {AggregateCollectionTypeTag}, but " +
                $"{role}Layout is empty.");
        }
        if (tag != AggregateCollectionTypeTag && layout.Count != 0)
        {
            throw new WeaverException(
                $"{site} supplies non-empty {role}Layout for non-aggregate {role} tag {tag}.");
        }
    }

    private static void ValidateUnusedAggregateRole(
        string site,
        string role,
        byte tag,
        IReadOnlyList<ManifestLayoutLeaf> layout)
    {
        if (tag != 0 || layout.Count != 0)
        {
            throw new WeaverException(
                $"{site} unused {role} role must use tag 0 and an empty layout.");
        }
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

    private static Dictionary<string, uint> ComputeCanonicalFieldIds(ManifestType type)
    {
        int[] offsets = ComputeLayout(type.FixedFields);
        var fixedFields = type.FixedFields
            .Select((field, index) => (Field: field, Offset: offsets[index]))
            .OrderBy(item => item.Offset)
            .ThenBy(item => item.Field.Name, System.StringComparer.Ordinal)
            .ThenBy(item => item.Field.Tag)
            .ToArray();
        var dynamicFields = type.DynamicFields
            .OrderBy(field => field.Name, System.StringComparer.Ordinal)
            .ToArray();
        int total = checked(fixedFields.Length + dynamicFields.Length);
        if (total == 0)
            return new Dictionary<string, uint>(System.StringComparer.Ordinal);
        var result = new Dictionary<string, uint>(total, System.StringComparer.Ordinal);
        uint fieldId = 1;
        foreach ((ManifestField field, _) in fixedFields)
        {
            if (!result.TryAdd(field.Name, fieldId++))
                throw new WeaverException($"layout '{type.FullName}' repeats canonical field '{field.Name}'.");
        }
        foreach (ManifestDynamicField field in dynamicFields)
        {
            if (!result.TryAdd(field.Name, fieldId++))
                throw new WeaverException($"layout '{type.FullName}' repeats canonical field '{field.Name}'.");
        }
        return result;
    }

    private static uint CanonicalFieldId(ManifestType type, string storageName)
    {
        Dictionary<string, uint> fieldIds = ComputeCanonicalFieldIds(type);
        return fieldIds.TryGetValue(storageName, out uint fieldId)
            ? fieldId
            : throw new WeaverException(
                $"layout '{type.FullName}' has no deterministic field ID for '{storageName}'.");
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
                if (field.MemberPath.Count != 1)
                {
                    continue;
                }

                (TypeDefinition declaring, FieldDefinition definition)? located =
                    LocateField(scriptType, field.MemberPath[0]);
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
                uint fieldId = CanonicalFieldId(manifestType, field.Name);

                if (plan.TryGetValue(definition, out WovenField? existing))
                {
                    if (existing.Offset != offsets[i] || existing.FieldId != fieldId)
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
                    declaring, definition, offsets[i], field.Size, field.Tag, kind, refElement,
                    field.HasInitializer)
                {
                    FieldId = fieldId,
                });
            }

            // Variable-size dynamic fields carry no repr(C) offset; a woven string
            // is stored by name in native DynamicScriptFields. Only scalar strings
            // are woven at this tier; later native weaving passes handle the
            // remaining dynamic scalar and collection shapes.
            foreach (ManifestDynamicField dynamicField in manifestType.DynamicFields)
            {
                if (dynamicField.MemberPath.Count != 1)
                {
                    continue;
                }
                if (dynamicField.Kind != DynamicScalarKind || dynamicField.ValueTag != DynamicStringTypeTag)
                {
                    continue;
                }

                (TypeDefinition declaring, FieldDefinition definition)? locatedString =
                    LocateField(scriptType, dynamicField.MemberPath[0]);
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
                    declaring, definition, 0, 0, DynamicStringTypeTag, FieldWeaveKind.StringDynamic, null,
                    dynamicField.HasInitializer)
                {
                    FieldId = CanonicalFieldId(manifestType, dynamicField.Name),
                });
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
                if (dynamicField.MemberPath.Count != 1)
                {
                    continue;
                }
                if (dynamicField.Kind != DynamicArrayKind)
                {
                    continue;
                }
                if (!IsDefinedCollectionElementTag(dynamicField.ElementTag))
                {
                    throw new WeaverException(
                        $"dynamic array field '{manifestType.FullName}.{dynamicField.Name}' carries " +
                        $"unsupported element tag {dynamicField.ElementTag}; the source generator and " +
                        "weaver are out of step.");
                }

                (TypeDefinition declaring, FieldDefinition definition)? located =
                    LocateField(scriptType, dynamicField.MemberPath[0]);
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
                AggregateRoleCodec? aggregateCodec = ValidateAggregateRole(
                    module, definition, "element", dynamicField.ElementTag, elementType,
                    dynamicField.ElementLayout);
                ValidateScalarCollectionType(
                    definition, "array", "element", dynamicField.ElementTag, elementType);
                (ElementMarshalKind elementKind, TypeReference refTypeArg) =
                    ClassifyElement(
                        dynamicField.ElementTag,
                        elementType,
                        definition,
                        dynamicField.ReferenceContract);
                var woven = new WovenArrayField(
                    declaring,
                    definition,
                    dynamicField.ElementTag,
                    elementType,
                    elementKind,
                    module.ImportReference(refTypeArg),
                    dynamicField.HasInitializer)
                {
                    AggregateCodec = aggregateCodec,
                    FieldId = CanonicalFieldId(manifestType, dynamicField.Name),
                };
                plan.Add(definition, woven);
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
                if (dynamicField.MemberPath.Count != 1)
                {
                    continue;
                }
                if (dynamicField.Kind != DynamicListKind)
                {
                    continue;
                }
                if (!IsDefinedCollectionElementTag(dynamicField.ElementTag))
                {
                    throw new WeaverException(
                        $"dynamic list field '{manifestType.FullName}.{dynamicField.Name}' carries " +
                        $"unsupported element tag {dynamicField.ElementTag}; the source generator and " +
                        "weaver are out of step.");
                }

                (TypeDefinition declaring, FieldDefinition definition)? located =
                    LocateField(scriptType, dynamicField.MemberPath[0]);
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
                AggregateRoleCodec? aggregateCodec = ValidateAggregateRole(
                    module, definition, "element", dynamicField.ElementTag, elementType,
                    dynamicField.ElementLayout);
                ValidateScalarCollectionType(
                    definition, "list", "element", dynamicField.ElementTag, elementType);
                (ElementMarshalKind elementKind, TypeReference _) =
                    ClassifyElement(
                        dynamicField.ElementTag,
                        elementType,
                        definition,
                        dynamicField.ReferenceContract);
                var woven = new WovenListField(
                    declaring,
                    definition,
                    dynamicField.ElementTag,
                    elementType,
                    elementKind,
                    dynamicField.HasInitializer)
                {
                    AggregateCodec = aggregateCodec,
                    FieldId = CanonicalFieldId(manifestType, dynamicField.Name),
                };
                plan.Add(definition, woven);
            }
        }

        return plan;
    }

    // ------------------------------------------------------------------
    // Dictionary / set plans
    // ------------------------------------------------------------------

    private static Dictionary<FieldDefinition, WovenDictionaryField> BuildDictionaryPlan(
        WeaveContext context, ModuleDefinition module, List<ManifestType> manifestTypes)
    {
        var typesByName = new Dictionary<string, TypeDefinition>(System.StringComparer.Ordinal);
        foreach (TypeDefinition type in module.GetTypes())
        {
            typesByName[type.FullName.Replace('/', '.')] = type;
        }

        var plan = new Dictionary<FieldDefinition, WovenDictionaryField>();
        foreach (ManifestType manifestType in manifestTypes)
        {
            if (!typesByName.TryGetValue(manifestType.FullName, out TypeDefinition? scriptType))
            {
                continue;
            }

            foreach (ManifestDynamicField dynamicField in manifestType.DynamicFields)
            {
                if (dynamicField.MemberPath.Count != 1)
                {
                    continue;
                }
                if (dynamicField.Kind != DynamicDictionaryKind)
                {
                    continue;
                }

                if (!IsSupportedDictionaryKeyTag(dynamicField.KeyTag))
                {
                    throw new WeaverException(
                        $"dynamic dictionary field '{manifestType.FullName}.{dynamicField.Name}' carries " +
                        $"unsupported key tag {dynamicField.KeyTag}; dictionary keys must be scalar, enum, " +
                        "string, or aggregate struct values.");
                }

                if (!IsDefinedCollectionElementTag(dynamicField.ValueTag))
                {
                    throw new WeaverException(
                        $"dynamic dictionary field '{manifestType.FullName}.{dynamicField.Name}' carries " +
                        $"unsupported value tag {dynamicField.ValueTag}; the source generator and weaver " +
                        "are out of step.");
                }

                (TypeDefinition declaring, FieldDefinition definition)? located =
                    LocateField(scriptType, dynamicField.MemberPath[0]);
                if (located is null)
                {
                    throw new WeaverException(
                        $"ECS field manifest lists dynamic dictionary field '{dynamicField.Name}' on " +
                        $"'{manifestType.FullName}', but no such instance field exists on the type or its " +
                        "base chain. The generated manifest and the compiled assembly are out of step; rebuild.");
                }

                (TypeDefinition declaring, FieldDefinition definition) = located.Value;
                if (definition.FieldType is not GenericInstanceType dictionaryType ||
                    dictionaryType.ElementType.FullName != DictionaryOpenTypeFullName ||
                    dictionaryType.GenericArguments.Count != 2)
                {
                    throw new WeaverException(
                        $"field '{definition.FullName}' is tagged as a dynamic dictionary (kind " +
                        $"{DynamicDictionaryKind}) but its type is '{definition.FieldType.FullName}', not a " +
                        "Dictionary<TKey,TValue>. The generated manifest and compiled assembly are out of step; rebuild.");
                }

                if (declaring.Module != module)
                {
                    context.Diagnostics.Add(
                        $"Acacia.Weaver : warning ACACIAWEAVE011 : script '{manifestType.FullName}' inherits " +
                        $"serialized dictionary field '{dynamicField.Name}' from '{declaring.FullName}' in " +
                        "another assembly; cross-assembly inherited field weaving is not yet supported, so " +
                        "this field is not re-woven.");
                    continue;
                }

                if (plan.ContainsKey(definition))
                {
                    continue;
                }

                TypeReference keyType = module.ImportReference(dictionaryType.GenericArguments[0]);
                TypeReference valueType = module.ImportReference(dictionaryType.GenericArguments[1]);
                AggregateRoleCodec? keyAggregateCodec = ValidateAggregateRole(
                    module, definition, "key", dynamicField.KeyTag, keyType, dynamicField.KeyLayout);
                AggregateRoleCodec? valueAggregateCodec = ValidateAggregateRole(
                    module, definition, "value", dynamicField.ValueTag, valueType,
                    dynamicField.ValueLayout);
                if (dynamicField.ElementLayout.Count != 0)
                {
                    throw new WeaverException(
                        $"dynamic dictionary field '{definition.FullName}' supplies elementLayout; " +
                        "dictionary aggregate metadata belongs in keyLayout/valueLayout.");
                }

                byte? compiledKeyTag = ScalarTagForType(keyType);
                if (dynamicField.KeyTag != AggregateCollectionTypeTag &&
                    (compiledKeyTag is null || compiledKeyTag.Value != dynamicField.KeyTag))
                {
                    throw new WeaverException(
                        $"dynamic dictionary field '{definition.FullName}' carries key tag " +
                        $"{dynamicField.KeyTag}, but its compiled key type '{keyType.FullName}' maps to " +
                        $"{(compiledKeyTag is null ? "no supported scalar key tag" : $"tag {compiledKeyTag.Value}")}. " +
                        "The source generator and the compiled assembly are out of step; rebuild.");
                }
                if (dynamicField.ValueTag <= MaxDynamicScalarTag)
                {
                    byte? compiledValueTag = ScalarTagForType(valueType);
                    if (compiledValueTag is null || compiledValueTag.Value != dynamicField.ValueTag)
                    {
                        throw new WeaverException(
                            $"dynamic dictionary field '{definition.FullName}' carries value tag " +
                            $"{dynamicField.ValueTag}, but its compiled value type '{valueType.FullName}' maps to " +
                            $"{(compiledValueTag is null ? "no supported scalar value tag" : $"tag {compiledValueTag.Value}")}. " +
                            "The source generator and the compiled assembly are out of step; rebuild.");
                    }
                }
                (ElementMarshalKind keyKind, TypeReference _) =
                    ClassifyElement(dynamicField.KeyTag, keyType, definition);
                (ElementMarshalKind valueKind, TypeReference _) =
                    ClassifyElement(
                        dynamicField.ValueTag,
                        valueType,
                        definition,
                        dynamicField.ReferenceContract);
                var woven = new WovenDictionaryField(
                    declaring,
                    definition,
                    dynamicField.KeyTag,
                    dynamicField.ValueTag,
                    keyType,
                    valueType,
                    keyKind,
                    valueKind,
                    dynamicField.HasInitializer)
                {
                    KeyAggregateCodec = keyAggregateCodec,
                    ValueAggregateCodec = valueAggregateCodec,
                    FieldId = CanonicalFieldId(manifestType, dynamicField.Name),
                };
                plan.Add(definition, woven);
            }
        }

        return plan;
    }

    private static bool IsSupportedDictionaryKeyTag(byte tag)
        => tag <= 16 || tag == AggregateCollectionTypeTag;

    private static bool IsDefinedCollectionElementTag(byte tag)
        => tag <= SerializedReferenceRidTypeTag;

    private static AggregateRoleCodec? ValidateAggregateRole(
        ModuleDefinition module,
        FieldDefinition field,
        string role,
        byte tag,
        TypeReference compiledType,
        IReadOnlyList<ManifestLayoutLeaf> layout)
    {
        if (tag != AggregateCollectionTypeTag)
        {
            if (layout.Count != 0)
            {
                throw new WeaverException(
                    $"dynamic collection field '{field.FullName}' supplies a non-empty {role}Layout " +
                    $"for scalar/reference {role} tag {tag}; only aggregate tag " +
                    $"{AggregateCollectionTypeTag} may carry a flattened role layout.");
            }
            return null;
        }

        TypeDefinition? definition = SafeResolve(compiledType);
        if (definition is null || !definition.IsValueType || definition.IsEnum)
        {
            throw new WeaverException(
                $"dynamic collection field '{field.FullName}' marks its {role} as aggregate tag " +
                $"{AggregateCollectionTypeTag}, but compiled {role} type '{compiledType.FullName}' is " +
                "not a struct. Aggregate collection roles require [Serializable] struct types.");
        }
        if (!definition.IsSerializable)
        {
            throw new WeaverException(
                $"dynamic collection field '{field.FullName}' marks compiled {role} struct " +
                $"'{compiledType.FullName}' as aggregate tag {AggregateCollectionTypeTag}, but the type " +
                "is not [Serializable].");
        }
        if (layout.Count == 0)
        {
            throw new WeaverException(
                $"dynamic collection field '{field.FullName}' marks its {role} as aggregate tag " +
                $"{AggregateCollectionTypeTag}, but {role}Layout is empty.");
        }

        ValidateAggregateReferenceLayoutContracts(
            module,
            compiledType,
            layout,
            $"dynamic collection field '{field.FullName}' {role}");

        return new AggregateRoleCodec(
            $"{field.Name}_{role}", module.ImportReference(compiledType), layout);
    }

    private static void ValidateScalarCollectionType(
        FieldDefinition field,
        string collectionKind,
        string role,
        byte tag,
        TypeReference compiledType)
    {
        if (tag > MaxDynamicScalarTag)
        {
            return;
        }
        byte? compiledTag = ScalarTagForType(compiledType);
        if (compiledTag is null || compiledTag.Value != tag)
        {
            throw new WeaverException(
                $"dynamic {collectionKind} field '{field.FullName}' carries {role} tag {tag}, but its " +
                $"compiled {role} type '{compiledType.FullName}' maps to " +
                $"{(compiledTag is null ? $"no supported scalar {role} tag" : $"tag {compiledTag.Value}")}. " +
                "The source generator and the compiled assembly are out of step; rebuild.");
        }
    }

    private static byte? ScalarTagForType(TypeReference type)
    {
        TypeDefinition? resolved = SafeResolve(type);
        if (resolved?.IsEnum == true)
        {
            FieldDefinition? underlying = resolved.Fields.FirstOrDefault(f => f.Name == "value__");
            return underlying is null ? null : ScalarTagForType(underlying.FieldType);
        }

        return type.FullName switch
        {
            "System.Single" => 0,
            "System.Int32" => 1,
            "System.Boolean" => 2,
            "System.Double" => 3,
            "System.Int64" => 4,
            "System.Int16" => 5,
            "System.UInt32" => 6,
            "System.UInt64" => 7,
            "System.Numerics.Vector2" => 8,
            "System.Numerics.Vector3" => 9,
            "System.Numerics.Vector4" => 10,
            "System.Numerics.Quaternion" => 11,
            "System.Byte" => 12,
            StringFullName => 13,
            "System.SByte" => 14,
            "System.UInt16" => 15,
            "System.Char" => 16,
            _ => null,
        };
    }

    private static Dictionary<FieldDefinition, WovenSetField> BuildSetPlan(
        WeaveContext context, ModuleDefinition module, List<ManifestType> manifestTypes)
    {
        var typesByName = new Dictionary<string, TypeDefinition>(System.StringComparer.Ordinal);
        foreach (TypeDefinition type in module.GetTypes())
        {
            typesByName[type.FullName.Replace('/', '.')] = type;
        }

        var plan = new Dictionary<FieldDefinition, WovenSetField>();
        foreach (ManifestType manifestType in manifestTypes)
        {
            if (!typesByName.TryGetValue(manifestType.FullName, out TypeDefinition? scriptType))
            {
                continue;
            }

            foreach (ManifestDynamicField dynamicField in manifestType.DynamicFields)
            {
                if (dynamicField.MemberPath.Count != 1)
                {
                    continue;
                }
                if (dynamicField.Kind != DynamicSetKind)
                {
                    continue;
                }

                if (!IsDefinedCollectionElementTag(dynamicField.ElementTag))
                {
                    throw new WeaverException(
                        $"dynamic set field '{manifestType.FullName}.{dynamicField.Name}' carries unsupported " +
                        $"element tag {dynamicField.ElementTag}; the source generator and weaver are out of step.");
                }

                (TypeDefinition declaring, FieldDefinition definition)? located =
                    LocateField(scriptType, dynamicField.MemberPath[0]);
                if (located is null)
                {
                    throw new WeaverException(
                        $"ECS field manifest lists dynamic set field '{dynamicField.Name}' on " +
                        $"'{manifestType.FullName}', but no such instance field exists on the type or its " +
                        "base chain. The generated manifest and the compiled assembly are out of step; rebuild.");
                }

                (TypeDefinition declaring, FieldDefinition definition) = located.Value;
                if (definition.FieldType is not GenericInstanceType setType ||
                    setType.ElementType.FullName != HashSetOpenTypeFullName ||
                    setType.GenericArguments.Count != 1)
                {
                    throw new WeaverException(
                        $"field '{definition.FullName}' is tagged as a dynamic set (kind {DynamicSetKind}) " +
                        $"but its type is '{definition.FieldType.FullName}', not a HashSet<T>. The generated " +
                        "manifest and compiled assembly are out of step; rebuild.");
                }

                if (declaring.Module != module)
                {
                    context.Diagnostics.Add(
                        $"Acacia.Weaver : warning ACACIAWEAVE011 : script '{manifestType.FullName}' inherits " +
                        $"serialized set field '{dynamicField.Name}' from '{declaring.FullName}' in another " +
                        "assembly; cross-assembly inherited field weaving is not yet supported, so this field " +
                        "is not re-woven.");
                    continue;
                }

                if (plan.ContainsKey(definition))
                {
                    continue;
                }

                TypeReference elementType = module.ImportReference(setType.GenericArguments[0]);
                AggregateRoleCodec? aggregateCodec = ValidateAggregateRole(
                    module, definition, "element", dynamicField.ElementTag, elementType,
                    dynamicField.ElementLayout);
                if (dynamicField.ElementTag <= MaxDynamicScalarTag)
                {
                    byte? compiledElementTag = ScalarTagForType(elementType);
                    if (compiledElementTag is null || compiledElementTag.Value != dynamicField.ElementTag)
                    {
                        throw new WeaverException(
                            $"dynamic set field '{definition.FullName}' carries element tag " +
                            $"{dynamicField.ElementTag}, but its compiled element type '{elementType.FullName}' maps to " +
                            $"{(compiledElementTag is null ? "no supported scalar element tag" : $"tag {compiledElementTag.Value}")}. " +
                            "The source generator and the compiled assembly are out of step; rebuild.");
                    }
                }
                (ElementMarshalKind elementKind, TypeReference _) =
                    ClassifyElement(
                        dynamicField.ElementTag,
                        elementType,
                        definition,
                        dynamicField.ReferenceContract);
                var woven = new WovenSetField(
                    declaring,
                    definition,
                    dynamicField.ElementTag,
                    elementType,
                    elementKind,
                    dynamicField.HasInitializer)
                {
                    AggregateCodec = aggregateCodec,
                    FieldId = CanonicalFieldId(manifestType, dynamicField.Name),
                };
                plan.Add(definition, woven);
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
    private static (FieldWeaveKind, TypeReference?) ClassifyField(
        ManifestField field,
        FieldDefinition definition,
        TypeReference? effectiveFieldType = null)
    {
        TypeReference compiledFieldType = effectiveFieldType ?? definition.FieldType;
        if (field.Tag <= MaxLegacyValueTypeTag ||
            field.Tag is >= FirstExtendedValueTypeTag and <= LastExtendedValueTypeTag)
        {
            byte? compiledTag = ScalarTagForType(compiledFieldType);
            if (compiledTag != field.Tag)
            {
                throw new WeaverException(
                    $"fixed field '{definition.FullName}' carries tag {field.Tag}, but compiled type " +
                    $"'{compiledFieldType.FullName}' maps to " +
                    $"{(compiledTag is null ? "no supported fixed scalar tag" : $"tag {compiledTag.Value}")}. " +
                    "The source generator and compiled assembly are out of step; rebuild.");
            }
            ValidateFixedStorageShape(field, definition.FullName);
            return (FieldWeaveKind.Value, null);
        }

        if (field.Tag == AssetRefTypeTag)
        {
            if (compiledFieldType is not GenericInstanceType asset ||
                asset.ElementType.FullName != AssetRefOpenTypeName ||
                asset.GenericArguments.Count != 1)
            {
                throw new WeaverException(
                    $"field '{definition.FullName}' is tagged as an asset reference (tag {AssetRefTypeTag}) " +
                    $"but its type is '{compiledFieldType.FullName}', not an AssetRef<T>. The generated " +
                    "manifest and the compiled assembly are out of step; rebuild.");
            }

            ValidateFixedStorageShape(field, definition.FullName);
            return (FieldWeaveKind.AssetRef, asset.GenericArguments[0]);
        }

        if (field.Tag == WorldRefTypeTag)
        {
            if (InheritsFrom(compiledFieldType, NodeFullName))
            {
                ValidateFixedStorageShape(field, definition.FullName);
                return (FieldWeaveKind.NodeRef, compiledFieldType);
            }

            if (InheritsFrom(compiledFieldType, ComponentFullName))
            {
                ValidateFixedStorageShape(field, definition.FullName);
                return (FieldWeaveKind.ComponentRef, compiledFieldType);
            }

            throw new WeaverException(
                $"field '{definition.FullName}' is tagged as a world reference (tag {WorldRefTypeTag}) but its " +
                $"type '{compiledFieldType.FullName}' is neither a Node nor a Component. The generated " +
                "manifest and the compiled assembly are out of step; rebuild.");
        }

        if (field.Tag == SerializedReferenceRidTypeTag)
        {
            if (compiledFieldType.IsValueType || compiledFieldType is ByReferenceType)
            {
                throw new WeaverException(
                    $"field '{definition.FullName}' is tagged as a serialized reference RID (tag " +
                    $"{SerializedReferenceRidTypeTag}) but its compiled type " +
                    $"'{compiledFieldType.FullName}' is not a reference type. The generated manifest " +
                    "and the compiled assembly are out of step; rebuild.");
            }

            TypeDefinition? declaredType = SafeResolve(compiledFieldType);
            if (field.ReferenceContract is null || declaredType is null ||
                !string.Equals(
                    CanonicalClosedCecilTypeName(compiledFieldType),
                    field.ReferenceContract.DeclaredType,
                    StringComparison.Ordinal))
            {
                throw new WeaverException(
                    $"field '{definition.FullName}' is tagged as a serialized reference RID, but its " +
                    $"compiled type '{compiledFieldType.FullName}' does not match manifest contract " +
                    $"'{field.ReferenceContract?.DeclaredType ?? "<missing>"}'. The generated manifest " +
                    "and the compiled assembly are out of step; rebuild.");
            }

            ValidateFixedStorageShape(field, definition.FullName);
            return (FieldWeaveKind.SerializedReference, compiledFieldType);
        }

        throw new WeaverException(
            $"field '{definition.FullName}' carries unknown ECS type tag {field.Tag}; the source generator " +
            "and the weaver are out of step.");
    }

    private static void ValidateFixedStorageShape(ManifestField field, string site)
    {
        (int ExpectedSize, int ExpectedAlign) expected = field.Tag switch
        {
            0 or 1 or 6 => (4, 4),
            2 or 12 or 14 => (1, 1),
            3 or 4 or 7 => (8, 8),
            5 or 15 or 16 => (2, 2),
            8 => (8, 4),
            9 => (12, 4),
            10 or 11 => (16, 4),
            AssetRefTypeTag or WorldRefTypeTag => (16, 1),
            SerializedReferenceRidTypeTag => (8, 8),
            _ => throw new WeaverException(
                $"fixed field '{site}' carries unsupported storage tag {field.Tag}.")
        };
        if (field.Size != expected.ExpectedSize || field.Align != expected.ExpectedAlign)
        {
            throw new WeaverException(
                $"fixed field '{site}' carries size/align {field.Size}/{field.Align} for tag " +
                $"{field.Tag}, but the compiled storage contract requires " +
                $"{expected.ExpectedSize}/{expected.ExpectedAlign}. The source generator and compiled " +
                "assembly are out of step; rebuild.");
        }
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
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldstr, woven.StorageName);
            il.Emit(OpCodes.Call, api.ReadStringField);
            il.Emit(OpCodes.Ret);
            return;
        }

        if (woven.Kind == FieldWeaveKind.SerializedReference)
        {
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldc_I4, woven.Offset);
            il.Emit(OpCodes.Ldstr, woven.StorageName);
            il.Emit(OpCodes.Call, ReferenceReadMethod(module, api, woven));
            il.Emit(OpCodes.Ret);
            return;
        }

        if (woven.Kind != FieldWeaveKind.Value)
        {
            // Reference read: `return this.Read*RefField<T>(offset);`. The helper
            // reads the 16-byte GUID slot and materializes the live target.
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldc_I4, woven.Offset);
            il.Emit(OpCodes.Call, ReferenceReadMethod(module, api, woven));
            il.Emit(OpCodes.Ret);
            return;
        }

        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        il.Emit(OpCodes.Ldc_I4, woven.Offset);
        il.Emit(OpCodes.Ldc_I4, woven.Size);

        var read = new GenericInstanceMethod(api.ReadFixedField);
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
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldstr, woven.StorageName);
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Call, api.WriteStringField);
            il.Emit(OpCodes.Ret);
            return;
        }

        if (woven.Kind == FieldWeaveKind.SerializedReference)
        {
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldc_I4, woven.Offset);
            il.Emit(OpCodes.Ldstr, woven.StorageName);
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Call, ReferenceWriteMethod(module, api, woven));
            il.Emit(OpCodes.Ret);
            return;
        }

        if (woven.Kind != FieldWeaveKind.Value)
        {
            // Reference write: `this.Write*RefField(offset, value);`. The node and
            // component helpers take the base Node/Component (an implicit upcast of
            // the more-derived field type); the asset helper is generic.
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldc_I4, woven.Offset);
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Call, ReferenceWriteMethod(module, api, woven));
            il.Emit(OpCodes.Ret);
            return;
        }

        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        il.Emit(OpCodes.Ldc_I4, woven.Offset);
        il.Emit(OpCodes.Ldc_I4, woven.Size);
        il.Emit(OpCodes.Ldarg_1);

        var write = new GenericInstanceMethod(api.WriteFixedField);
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
            FieldWeaveKind.SerializedReference => api.ReadSerializedReferenceField,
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
            case FieldWeaveKind.SerializedReference:
                var serialized = new GenericInstanceMethod(api.WriteSerializedReferenceField);
                serialized.GenericArguments.Add(module.ImportReference(woven.ReferenceElement));
                return serialized;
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
        if (woven.AggregateCodec is not null)
        {
            CreateAggregateRoleCodecMethods(module, api, woven.DeclaringType, woven.AggregateCodec);
        }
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
        il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        il.Emit(OpCodes.Ldstr, woven.Field.Name);
        il.Emit(OpCodes.Ldarg_1);
        switch (woven.ElementKind)
        {
            case ElementMarshalKind.Aggregate:
                if (woven.AggregateCodec!.ContainsSerializedReferences)
                {
                    EmitReferenceAggregateCodecDelegates(
                        module,
                        il,
                        woven.AggregateCodec,
                        woven.ElementType);
                    il.Emit(OpCodes.Call, GenericMethodOver(
                        api.ReadReferenceAggregateArrayElement,
                        woven.ElementType));
                }
                else
                {
                    EmitAggregateCodecDelegate(
                        module,
                        il,
                        woven.AggregateCodec.Decode,
                        new ArrayType(module.TypeSystem.Byte),
                        woven.ElementType);
                    il.Emit(OpCodes.Call, GenericMethodOver(
                        api.ReadAggregateArrayElement, woven.ElementType));
                }
                break;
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
            case ElementMarshalKind.SerializedReference:
                il.Emit(OpCodes.Call, GenericMethodOver(
                    api.ReadSerializedReferenceArrayElement,
                    woven.ElementType));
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
        il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        il.Emit(OpCodes.Ldstr, woven.Field.Name);
        il.Emit(OpCodes.Ldarg_1);
        switch (woven.ElementKind)
        {
            case ElementMarshalKind.Aggregate:
                il.Emit(OpCodes.Ldarg_2);
                if (woven.AggregateCodec!.ContainsSerializedReferences)
                {
                    EmitReferenceAggregateCodecDelegates(
                        module,
                        il,
                        woven.AggregateCodec,
                        woven.ElementType);
                    il.Emit(OpCodes.Call, GenericMethodOver(
                        api.WriteReferenceAggregateArrayElement,
                        woven.ElementType));
                }
                else
                {
                    EmitAggregateCodecDelegate(
                        module,
                        il,
                        woven.AggregateCodec.Encode,
                        woven.ElementType,
                        new ArrayType(module.TypeSystem.Byte));
                    il.Emit(OpCodes.Call, GenericMethodOver(
                        api.WriteAggregateArrayElement, woven.ElementType));
                }
                break;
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
            case ElementMarshalKind.SerializedReference:
                il.Emit(OpCodes.Ldarg_2);
                il.Emit(OpCodes.Call, GenericMethodOver(
                    api.WriteSerializedReferenceArrayElement,
                    woven.ElementType));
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
        il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        il.Emit(OpCodes.Ldstr, woven.Field.Name);
        if (woven.AggregateCodec?.ContainsSerializedReferences == true)
        {
            EmitReferenceAggregateCodecDelegates(
                module,
                il,
                woven.AggregateCodec,
                woven.ElementType);
            il.Emit(OpCodes.Call, GenericMethodOver(
                api.ReadReferenceAggregateArrayLength,
                woven.ElementType));
        }
        else
        {
            il.Emit(OpCodes.Call, api.ReadArrayLength);
        }
        il.Emit(OpCodes.Ret);
    }

    private static void EmitArraySetAllBody(ModuleDefinition module, WeaveApi api, MethodDefinition setAll, WovenArrayField woven)
    {
        ILProcessor il = setAll.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        il.Emit(OpCodes.Ldstr, woven.Field.Name);
        switch (woven.ElementKind)
        {
            case ElementMarshalKind.Aggregate:
                il.Emit(OpCodes.Ldarg_1);
                if (woven.AggregateCodec!.ContainsSerializedReferences)
                {
                    EmitReferenceAggregateCodecDelegates(
                        module,
                        il,
                        woven.AggregateCodec,
                        woven.ElementType);
                    il.Emit(OpCodes.Call, GenericMethodOver(
                        api.WriteWholeReferenceAggregateArray,
                        woven.ElementType));
                }
                else
                {
                    EmitAggregateCodecDelegate(
                        module,
                        il,
                        woven.AggregateCodec.Encode,
                        woven.ElementType,
                        new ArrayType(module.TypeSystem.Byte));
                    il.Emit(OpCodes.Call, GenericMethodOver(
                        api.WriteWholeAggregateArray, woven.ElementType));
                }
                break;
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
            case ElementMarshalKind.SerializedReference:
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, GenericMethodOver(
                    api.WriteWholeSerializedReferenceArray,
                    woven.ElementType));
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
    private static MethodReference GenericMethodOver(MethodReference open, params TypeReference[] typeArguments)
    {
        var generic = new GenericInstanceMethod(open);
        foreach (TypeReference typeArgument in typeArguments)
        {
            generic.GenericArguments.Add(typeArgument);
        }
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
        if (woven.AggregateCodec is not null)
        {
            CreateAggregateRoleCodecMethods(module, api, woven.DeclaringType, woven.AggregateCodec);
        }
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
            ElementMarshalKind.AssetRef or ElementMarshalKind.NodeRef or
            ElementMarshalKind.ComponentRef or ElementMarshalKind.SerializedReference;
        MethodReference open = woven.ElementKind switch
        {
            ElementMarshalKind.Aggregate when
                woven.AggregateCodec!.ContainsSerializedReferences =>
                api.CreateReferenceAggregateListShim,
            ElementMarshalKind.Aggregate => api.CreateAggregateListShim,
            ElementMarshalKind.AssetRef => api.CreateAssetRefListShim,
            ElementMarshalKind.NodeRef => api.CreateNodeRefListShim,
            ElementMarshalKind.ComponentRef => api.CreateComponentRefListShim,
            ElementMarshalKind.SerializedReference => api.CreateSerializedReferenceListShim,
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
        il.Append(Instruction.Create(OpCodes.Ldc_I4, checked((int)woven.FieldId)));
        il.Append(Instruction.Create(OpCodes.Ldstr, woven.Field.Name));
        if (woven.ElementKind == ElementMarshalKind.Aggregate)
        {
            if (woven.AggregateCodec!.ContainsSerializedReferences)
            {
                EmitReferenceAggregateCodecDelegates(
                    module,
                    il,
                    woven.AggregateCodec,
                    woven.ElementType);
            }
            else
            {
                EmitAggregateCodecDelegate(
                    module,
                    il,
                    woven.AggregateCodec.Encode,
                    woven.ElementType,
                    new ArrayType(module.TypeSystem.Byte));
                EmitAggregateCodecDelegate(
                    module,
                    il,
                    woven.AggregateCodec.Decode,
                    new ArrayType(module.TypeSystem.Byte),
                    woven.ElementType);
            }
        }
        else if (!isRef)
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
        il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        il.Emit(OpCodes.Ldstr, woven.Field.Name);
        switch (woven.ElementKind)
        {
            case ElementMarshalKind.Aggregate:
                il.Emit(OpCodes.Ldarg_1);
                if (woven.AggregateCodec!.ContainsSerializedReferences)
                {
                    EmitReferenceAggregateCodecDelegates(
                        module,
                        il,
                        woven.AggregateCodec,
                        woven.ElementType);
                    il.Emit(OpCodes.Call, GenericMethodOver(
                        api.WriteWholeReferenceAggregateList,
                        woven.ElementType));
                }
                else
                {
                    EmitAggregateCodecDelegate(
                        module,
                        il,
                        woven.AggregateCodec.Encode,
                        woven.ElementType,
                        new ArrayType(module.TypeSystem.Byte));
                    il.Emit(OpCodes.Call, GenericMethodOver(
                        api.WriteWholeAggregateList, woven.ElementType));
                }
                break;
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
            case ElementMarshalKind.SerializedReference:
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, GenericMethodOver(
                    api.WriteWholeSerializedReferenceList,
                    woven.ElementType));
                break;
            default:
                il.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, GenericMethodOver(api.WriteWholeListValue, woven.ElementType));
                break;
        }

        il.Emit(OpCodes.Ret);
    }

    // ------------------------------------------------------------------
    // Dictionary / set shim-getter + set-all synthesis
    // ------------------------------------------------------------------

    private static void CreateDictionaryForwarders(
        ModuleDefinition module, WeaveApi api, WovenDictionaryField woven)
    {
        if (woven.KeyAggregateCodec is not null)
        {
            CreateAggregateRoleCodecMethods(module, api, woven.DeclaringType, woven.KeyAggregateCodec);
        }
        if (woven.ValueAggregateCodec is not null)
        {
            CreateAggregateRoleCodecMethods(module, api, woven.DeclaringType, woven.ValueAggregateCodec);
        }
        FieldDefinition field = woven.Field;
        MethodAttributes visibility = AccessorVisibility(field);
        GenericInstanceType shimType = MakeClosedType(
            module, api.AcaciaScriptDictionaryDef, woven.KeyType, woven.ValueType);

        var cache = new FieldDefinition(
            $"<{field.Name}>k__DictionaryShimCache", FieldAttributes.Private, shimType);
        woven.DeclaringType.Fields.Add(cache);
        woven.ShimCache = cache;

        var getter = new MethodDefinition(
            $"<{field.Name}>k__DictionaryShim",
            visibility | MethodAttributes.HideBySig,
            shimType);
        EmitDictionaryShimGetterBody(module, api, getter, woven, cache);
        woven.DeclaringType.Methods.Add(getter);
        woven.ShimGetter = getter;

        var setAll = new MethodDefinition(
            $"<{field.Name}>k__DictionarySetAll",
            visibility | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        setAll.Parameters.Add(new ParameterDefinition("value", ParameterAttributes.None, field.FieldType));
        EmitDictionarySetAllBody(module, api, setAll, woven);
        woven.DeclaringType.Methods.Add(setAll);
        woven.SetAll = setAll;
    }

    private static void EmitDictionaryShimGetterBody(
        ModuleDefinition module,
        WeaveApi api,
        MethodDefinition getter,
        WovenDictionaryField woven,
        FieldDefinition cache)
    {
        bool isAggregate = woven.KeyKind == ElementMarshalKind.Aggregate ||
                           woven.ValueKind == ElementMarshalKind.Aggregate;
        bool isSerializedReference =
            woven.ValueKind == ElementMarshalKind.SerializedReference;
        bool isReferenceAggregate =
            woven.ValueAggregateCodec?.ContainsSerializedReferences == true;
        bool isReference = woven.ValueKind is
            ElementMarshalKind.AssetRef or ElementMarshalKind.NodeRef or
            ElementMarshalKind.ComponentRef or ElementMarshalKind.SerializedReference;
        MethodReference open = woven.ValueKind switch
        {
            ElementMarshalKind.AssetRef => api.CreateAssetRefDictionaryShim,
            ElementMarshalKind.NodeRef => api.CreateNodeRefDictionaryShim,
            ElementMarshalKind.ComponentRef => api.CreateComponentRefDictionaryShim,
            ElementMarshalKind.SerializedReference =>
                api.CreateSerializedReferenceDictionaryValueShim,
            _ => api.CreateDictionaryShim,
        };
        if (isAggregate && !isSerializedReference)
        {
            open = isReferenceAggregate
                ? api.CreateReferenceAggregateDictionaryValueShim
                : api.CreateAggregateDictionaryShim;
        }
        MethodReference create = GenericMethodOver(open, woven.KeyType, woven.ValueType);

        ILProcessor il = getter.Body.GetILProcessor();
        var reload = Instruction.Create(OpCodes.Ldarg_0);
        il.Append(Instruction.Create(OpCodes.Ldarg_0));
        il.Append(Instruction.Create(OpCodes.Ldfld, cache));
        il.Append(Instruction.Create(OpCodes.Brtrue_S, reload));
        il.Append(Instruction.Create(OpCodes.Ldarg_0));
        il.Append(Instruction.Create(OpCodes.Ldarg_0));
        il.Append(Instruction.Create(OpCodes.Ldc_I4, checked((int)woven.FieldId)));
        il.Append(Instruction.Create(OpCodes.Ldstr, woven.Field.Name));
        il.Append(Instruction.Create(OpCodes.Ldc_I4, (int)woven.KeyTag));
        if (isSerializedReference)
        {
            EmitOptionalAggregateCodecDelegates(
                module, il, woven.KeyAggregateCodec, woven.KeyType);
        }
        else if (isReferenceAggregate)
        {
            EmitOptionalAggregateCodecDelegates(
                module, il, woven.KeyAggregateCodec, woven.KeyType);
            EmitReferenceAggregateCodecDelegates(
                module,
                il,
                woven.ValueAggregateCodec!,
                woven.ValueType);
        }
        else if (isAggregate)
        {
            il.Append(Instruction.Create(OpCodes.Ldc_I4, (int)woven.ValueTag));
            EmitOptionalAggregateCodecDelegates(
                module, il, woven.KeyAggregateCodec, woven.KeyType);
            EmitOptionalAggregateCodecDelegates(
                module, il, woven.ValueAggregateCodec, woven.ValueType);
        }
        else if (!isReference)
        {
            il.Append(Instruction.Create(OpCodes.Ldc_I4, (int)woven.ValueTag));
        }
        il.Append(Instruction.Create(OpCodes.Call, create));
        il.Append(Instruction.Create(OpCodes.Stfld, cache));
        il.Append(reload);
        il.Append(Instruction.Create(OpCodes.Ldfld, cache));
        il.Append(Instruction.Create(OpCodes.Ret));
    }

    private static void EmitDictionarySetAllBody(
        ModuleDefinition module, WeaveApi api, MethodDefinition setAll, WovenDictionaryField woven)
    {
        bool isAggregate = woven.KeyKind == ElementMarshalKind.Aggregate ||
                           woven.ValueKind == ElementMarshalKind.Aggregate;
        bool isSerializedReference =
            woven.ValueKind == ElementMarshalKind.SerializedReference;
        bool isReferenceAggregate =
            woven.ValueAggregateCodec?.ContainsSerializedReferences == true;
        bool isReference = woven.ValueKind is
            ElementMarshalKind.AssetRef or ElementMarshalKind.NodeRef or
            ElementMarshalKind.ComponentRef or ElementMarshalKind.SerializedReference;
        MethodReference open = woven.ValueKind switch
        {
            ElementMarshalKind.AssetRef => api.WriteWholeDictionaryAssetRefs,
            ElementMarshalKind.NodeRef => api.WriteWholeDictionaryNodeRefs,
            ElementMarshalKind.ComponentRef => api.WriteWholeDictionaryComponentRefs,
            ElementMarshalKind.SerializedReference =>
                api.WriteWholeSerializedReferenceDictionary,
            _ => api.WriteWholeDictionaryValue,
        };
        if (isAggregate && !isSerializedReference)
        {
            open = isReferenceAggregate
                ? api.WriteWholeReferenceAggregateDictionary
                : api.WriteWholeAggregateDictionary;
        }

        ILProcessor il = setAll.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        il.Emit(OpCodes.Ldstr, woven.Field.Name);
        il.Emit(OpCodes.Ldc_I4, (int)woven.KeyTag);
        if (isSerializedReference)
        {
            EmitOptionalAggregateCodecDelegates(
                module, il, woven.KeyAggregateCodec, woven.KeyType);
            il.Emit(OpCodes.Ldarg_1);
        }
        else if (isReferenceAggregate)
        {
            EmitOptionalAggregateCodecDelegates(
                module, il, woven.KeyAggregateCodec, woven.KeyType);
            il.Emit(OpCodes.Ldarg_1);
            EmitReferenceAggregateCodecDelegates(
                module,
                il,
                woven.ValueAggregateCodec!,
                woven.ValueType);
        }
        else if (isAggregate)
        {
            il.Emit(OpCodes.Ldc_I4, (int)woven.ValueTag);
            il.Emit(OpCodes.Ldarg_1);
            EmitOptionalAggregateCodecDelegates(
                module, il, woven.KeyAggregateCodec, woven.KeyType);
            EmitOptionalAggregateCodecDelegates(
                module, il, woven.ValueAggregateCodec, woven.ValueType);
        }
        else
        {
            if (!isReference)
            {
                il.Emit(OpCodes.Ldc_I4, (int)woven.ValueTag);
            }
            il.Emit(OpCodes.Ldarg_1);
        }
        il.Emit(OpCodes.Call, GenericMethodOver(open, woven.KeyType, woven.ValueType));
        il.Emit(OpCodes.Ret);
    }

    private static void CreateSetForwarders(
        ModuleDefinition module, WeaveApi api, WovenSetField woven)
    {
        if (woven.AggregateCodec is not null)
        {
            CreateAggregateRoleCodecMethods(module, api, woven.DeclaringType, woven.AggregateCodec);
        }
        FieldDefinition field = woven.Field;
        MethodAttributes visibility = AccessorVisibility(field);
        GenericInstanceType shimType = MakeClosedType(
            module, api.AcaciaScriptHashSetDef, woven.ElementType);

        var cache = new FieldDefinition(
            $"<{field.Name}>k__HashSetShimCache", FieldAttributes.Private, shimType);
        woven.DeclaringType.Fields.Add(cache);
        woven.ShimCache = cache;

        var getter = new MethodDefinition(
            $"<{field.Name}>k__HashSetShim",
            visibility | MethodAttributes.HideBySig,
            shimType);
        EmitSetShimGetterBody(module, api, getter, woven, cache);
        woven.DeclaringType.Methods.Add(getter);
        woven.ShimGetter = getter;

        var setAll = new MethodDefinition(
            $"<{field.Name}>k__HashSetSetAll",
            visibility | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        setAll.Parameters.Add(new ParameterDefinition("value", ParameterAttributes.None, field.FieldType));
        EmitSetSetAllBody(module, api, setAll, woven);
        woven.DeclaringType.Methods.Add(setAll);
        woven.SetAll = setAll;
    }

    private static void EmitSetShimGetterBody(
        ModuleDefinition module,
        WeaveApi api, MethodDefinition getter, WovenSetField woven, FieldDefinition cache)
    {
        bool isReference = woven.ElementKind is
            ElementMarshalKind.AssetRef or ElementMarshalKind.NodeRef or
            ElementMarshalKind.ComponentRef or ElementMarshalKind.SerializedReference;
        MethodReference open = woven.ElementKind switch
        {
            ElementMarshalKind.Aggregate when
                woven.AggregateCodec!.ContainsSerializedReferences =>
                api.CreateReferenceAggregateHashSetShim,
            ElementMarshalKind.Aggregate => api.CreateAggregateHashSetShim,
            ElementMarshalKind.AssetRef => api.CreateAssetRefHashSetShim,
            ElementMarshalKind.NodeRef => api.CreateNodeRefHashSetShim,
            ElementMarshalKind.ComponentRef => api.CreateComponentRefHashSetShim,
            ElementMarshalKind.SerializedReference => api.CreateSerializedReferenceHashSetShim,
            _ => api.CreateHashSetShim,
        };
        MethodReference create = GenericMethodOver(open, woven.ElementType);

        ILProcessor il = getter.Body.GetILProcessor();
        var reload = Instruction.Create(OpCodes.Ldarg_0);
        il.Append(Instruction.Create(OpCodes.Ldarg_0));
        il.Append(Instruction.Create(OpCodes.Ldfld, cache));
        il.Append(Instruction.Create(OpCodes.Brtrue_S, reload));
        il.Append(Instruction.Create(OpCodes.Ldarg_0));
        il.Append(Instruction.Create(OpCodes.Ldarg_0));
        il.Append(Instruction.Create(OpCodes.Ldc_I4, checked((int)woven.FieldId)));
        il.Append(Instruction.Create(OpCodes.Ldstr, woven.Field.Name));
        if (woven.ElementKind == ElementMarshalKind.Aggregate)
        {
            if (woven.AggregateCodec!.ContainsSerializedReferences)
            {
                EmitReferenceAggregateCodecDelegates(
                    module,
                    il,
                    woven.AggregateCodec,
                    woven.ElementType);
            }
            else
            {
                EmitAggregateCodecDelegate(
                    module,
                    il,
                    woven.AggregateCodec.Encode,
                    woven.ElementType,
                    new ArrayType(module.TypeSystem.Byte));
                EmitAggregateCodecDelegate(
                    module,
                    il,
                    woven.AggregateCodec.Decode,
                    new ArrayType(module.TypeSystem.Byte),
                    woven.ElementType);
            }
        }
        else if (!isReference)
        {
            il.Append(Instruction.Create(OpCodes.Ldc_I4, (int)woven.ElementTag));
        }
        il.Append(Instruction.Create(OpCodes.Call, create));
        il.Append(Instruction.Create(OpCodes.Stfld, cache));
        il.Append(reload);
        il.Append(Instruction.Create(OpCodes.Ldfld, cache));
        il.Append(Instruction.Create(OpCodes.Ret));
    }

    private static void EmitSetSetAllBody(
        ModuleDefinition module, WeaveApi api, MethodDefinition setAll, WovenSetField woven)
    {
        bool isReference = woven.ElementKind is
            ElementMarshalKind.AssetRef or ElementMarshalKind.NodeRef or
            ElementMarshalKind.ComponentRef or ElementMarshalKind.SerializedReference;
        MethodReference open = woven.ElementKind switch
        {
            ElementMarshalKind.Aggregate when
                woven.AggregateCodec!.ContainsSerializedReferences =>
                api.WriteWholeReferenceAggregateHashSet,
            ElementMarshalKind.Aggregate => api.WriteWholeAggregateHashSet,
            ElementMarshalKind.AssetRef => api.WriteWholeHashSetAssetRefs,
            ElementMarshalKind.NodeRef => api.WriteWholeHashSetNodeRefs,
            ElementMarshalKind.ComponentRef => api.WriteWholeHashSetComponentRefs,
            ElementMarshalKind.SerializedReference => api.WriteWholeSerializedReferenceHashSet,
            _ => api.WriteWholeHashSetValue,
        };

        ILProcessor il = setAll.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        il.Emit(OpCodes.Ldstr, woven.Field.Name);
        if (woven.ElementKind == ElementMarshalKind.Aggregate)
        {
            il.Emit(OpCodes.Ldarg_1);
            if (woven.AggregateCodec!.ContainsSerializedReferences)
            {
                EmitReferenceAggregateCodecDelegates(
                    module,
                    il,
                    woven.AggregateCodec,
                    woven.ElementType);
            }
            else
            {
                EmitAggregateCodecDelegate(
                    module,
                    il,
                    woven.AggregateCodec.Encode,
                    woven.ElementType,
                    new ArrayType(module.TypeSystem.Byte));
            }
        }
        else
        {
            if (!isReference)
            {
                il.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
            }
            il.Emit(OpCodes.Ldarg_1);
        }
        il.Emit(OpCodes.Call, GenericMethodOver(open, woven.ElementType));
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
        ModuleDefinition module, MethodDefinition memberDefinition, params TypeReference[] typeArguments)
    {
        MethodReference imported = module.ImportReference(memberDefinition);
        var closed = new GenericInstanceType(imported.DeclaringType);
        foreach (TypeReference typeArgument in typeArguments)
        {
            closed.GenericArguments.Add(typeArgument);
        }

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
        ModuleDefinition module, TypeDefinition typeDefinition, params TypeReference[] typeArguments)
    {
        var closed = new GenericInstanceType(module.ImportReference(typeDefinition));
        foreach (TypeReference typeArgument in typeArguments)
        {
            closed.GenericArguments.Add(typeArgument);
        }
        return closed;
    }

    // ------------------------------------------------------------------
    // Call-site rewrite
    // ------------------------------------------------------------------

    /// <summary>
    /// Constructor stores are only removable when they are the compiler-emitted
    /// realization of a declaration initializer that the manifest captured as a
    /// native default. An explicit constructor-body assignment is ordinary C#
    /// behavior; silently dropping it would corrupt semantics. The source
    /// generator diagnoses those writes from syntax, while this IL-level check is
    /// the defense in depth that also covers hand-authored or stale manifests.
    /// </summary>
    private static void ValidateConstructorFieldStores(
        List<MethodDefinition> methods,
        IEnumerable<WovenField> scalarFields,
        IEnumerable<WovenArrayField> arrayFields,
        IEnumerable<WovenListField> listFields,
        IEnumerable<WovenDictionaryField> dictionaryFields,
        IEnumerable<WovenSetField> setFields,
        IEnumerable<WovenAggregateField> aggregateFields)
    {
        var policies = new Dictionary<FieldDefinition, bool>();
        foreach (WovenField field in scalarFields)
        {
            policies[field.Field] = field.HasInitializer;
        }
        foreach (WovenArrayField field in arrayFields)
        {
            policies[field.Field] = field.HasInitializer;
        }
        foreach (WovenListField field in listFields)
        {
            policies[field.Field] = field.HasInitializer;
        }
        foreach (WovenDictionaryField field in dictionaryFields)
        {
            policies[field.Field] = field.HasInitializer;
        }
        foreach (WovenSetField field in setFields)
        {
            policies[field.Field] = field.HasInitializer;
        }
        foreach (WovenAggregateField field in aggregateFields)
        {
            policies[field.Field] = field.Manifest.MemberPath.Count > 0 &&
                field.Leaves.Any(leaf =>
                    leaf.FixedField?.HasInitializer == true ||
                    leaf.DynamicField?.HasInitializer == true);
        }

        var violations = new List<string>();
        foreach (MethodDefinition method in methods.Where(m => m.IsConstructor && !m.IsStatic))
        {
            if (!policies.Keys.Any(field =>
                    IsSameOrBaseType(field.DeclaringType, method.DeclaringType)))
            {
                continue;
            }
            var constructorState = new ConstructorHelperState(method, true, false);
            ValidateConstructorPolymorphicCalls(
                constructorState, method.DeclaringType, violations);
            int constructorCallIndex = method.Body.Instructions
                .Select((instruction, index) => (instruction, index))
                .Where(item => item.instruction.OpCode == OpCodes.Call &&
                    item.instruction.Operand is MethodReference reference && reference.Name == ".ctor")
                .Select(item => item.index)
                .DefaultIfEmpty(-1)
                .First();
            bool delegatesToSameType = method.Body.Instructions.Any(instruction =>
                (instruction.OpCode == OpCodes.Call || instruction.OpCode == OpCodes.Callvirt) &&
                instruction.Operand is MethodReference reference &&
                reference.Name == ".ctor" &&
                reference.DeclaringType.FullName == method.DeclaringType.FullName);
            var counts = new Dictionary<FieldDefinition, int>();
            foreach (Instruction instruction in method.Body.Instructions)
            {
                if (instruction.Operand is not FieldReference reference)
                {
                    continue;
                }

                FieldDefinition? definition = reference.Resolve();
                if (definition is null || !policies.ContainsKey(definition))
                {
                    continue;
                }
                ReceiverKind receiver = GetFieldReceiverKind(method, instruction);
                if (receiver == ReceiverKind.OtherArgument)
                {
                    continue;
                }
                if (receiver == ReceiverKind.Unknown)
                {
                    violations.Add(
                        $"  {definition.DeclaringType.FullName}.{definition.Name} has an unproven receiver " +
                        $"in {method.FullName}; constructor access is only safe on a known other instance");
                    continue;
                }

                if (definition.DeclaringType != method.DeclaringType)
                {
                    if (IsSameOrBaseType(definition.DeclaringType, method.DeclaringType))
                    {
                        violations.Add(
                            $"  inherited woven field {definition.DeclaringType.FullName}.{definition.Name} " +
                            $"accessed through this in {method.FullName} before native field storage is attached");
                    }
                    continue;
                }

                if (instruction.OpCode == OpCodes.Ldfld || instruction.OpCode == OpCodes.Ldflda)
                {
                    violations.Add(
                        $"  {definition.DeclaringType.FullName}.{definition.Name} read in " +
                        $"{method.FullName} before native field storage is attached");
                    continue;
                }
                if (instruction.OpCode != OpCodes.Stfld)
                {
                    continue;
                }

                if (method.Body.Instructions.IndexOf(instruction) > constructorCallIndex)
                {
                    violations.Add(
                        $"  {definition.DeclaringType.FullName}.{definition.Name} is stored after the " +
                        $"constructor-chain call in {method.FullName}; it is an explicit constructor-body write");
                    continue;
                }

                counts.TryGetValue(definition, out int count);
                counts[definition] = count + 1;
            }

            foreach ((FieldDefinition field, int count) in counts)
            {
                bool hasInitializer = policies[field];
                if (delegatesToSameType || !hasInitializer || count > 1)
                {
                    violations.Add(
                        $"  {field.DeclaringType.FullName}.{field.Name} written {count} time(s) in " +
                        $"{method.FullName}; manifest hasInitializer={hasInitializer.ToString().ToLowerInvariant()}");
                }
            }

            foreach (ConstructorHelperState helperState in ReachableConstructorHelpers(method))
            {
                MethodDefinition helper = helperState.Method;
                ValidateConstructorPolymorphicCalls(
                    helperState, method.DeclaringType, violations);
                foreach (Instruction instruction in helper.Body.Instructions)
                {
                    if (instruction.Operand is not FieldReference reference ||
                        (instruction.OpCode != OpCodes.Ldfld &&
                         instruction.OpCode != OpCodes.Stfld &&
                         instruction.OpCode != OpCodes.Ldflda))
                    {
                        continue;
                    }

                    FieldDefinition? field = reference.Resolve();
                    if (field is null || !policies.ContainsKey(field) ||
                        !IsSameOrBaseType(field.DeclaringType, method.DeclaringType) ||
                        !ReceiverMayAliasConstructorThis(
                            helperState, GetFieldReceiverKind(helper, instruction)))
                    {
                        continue;
                    }

                    violations.Add(
                        $"  {field.DeclaringType.FullName}.{field.Name} accessed by {helper.FullName}, " +
                        $"which is called from {method.FullName} before native field storage is attached");
                }
            }
        }

        if (violations.Count > 0)
        {
            throw new WeaverException(
                "a constructor writes a woven serialized field outside its declaration initializer. " +
                "Move the value to the field declaration so Acacia can bake it into native defaults, " +
                "or perform the assignment from a lifecycle callback after the script is attached. Sites:\n" +
                string.Join("\n", violations));
        }
    }

    private static void ValidateConstructorPolymorphicCalls(
        ConstructorHelperState state,
        TypeDefinition scriptType,
        List<string> violations)
    {
        foreach (Instruction instruction in state.Method.Body.Instructions)
        {
            if (instruction.OpCode != OpCodes.Callvirt ||
                instruction.Operand is not MethodReference reference ||
                !ReceiverMayAliasConstructorThis(
                    state, GetCallReceiverKind(state.Method, instruction, reference)))
            {
                continue;
            }

            MethodDefinition? target;
            TypeDefinition? declaringType;
            try
            {
                target = reference.Resolve();
                declaringType = reference.DeclaringType.Resolve();
            }
            catch (AssemblyResolutionException)
            {
                target = null;
                declaringType = null;
            }

            bool virtualScriptCall = target is not null && target.IsVirtual &&
                IsSameOrBaseType(target.DeclaringType, scriptType);
            bool interfaceDispatch = declaringType?.IsInterface == true;
            if (!virtualScriptCall && !interfaceDispatch)
            {
                continue;
            }

            violations.Add(
                $"  polymorphic script call {reference.FullName} from {state.Method.FullName} " +
                "can dispatch through the constructing instance before native field storage is attached");
        }
    }

    private static IEnumerable<ConstructorHelperState> ReachableConstructorHelpers(
        MethodDefinition constructor)
    {
        var reached = new Dictionary<MethodDefinition, (bool ThisAlias, bool ArgumentAlias)>();
        var pending = new Stack<ConstructorHelperState>();
        pending.Push(new ConstructorHelperState(constructor, true, false));

        while (pending.Count > 0)
        {
            ConstructorHelperState currentState = pending.Pop();
            MethodDefinition current = currentState.Method;
            foreach (Instruction instruction in current.Body.Instructions)
            {
                bool isDelegateTarget = (instruction.OpCode == OpCodes.Ldftn ||
                    instruction.OpCode == OpCodes.Ldvirtftn) &&
                    IsImmediatelyInvokedDelegateTarget(instruction);
                if ((!isDelegateTarget && instruction.OpCode != OpCodes.Call &&
                     instruction.OpCode != OpCodes.Callvirt) ||
                    instruction.Operand is not MethodReference reference)
                {
                    continue;
                }

                MethodDefinition? target;
                try
                {
                    target = reference.Resolve();
                }
                catch (AssemblyResolutionException)
                {
                    continue;
                }

                if (target is null || !target.HasBody || target.IsConstructor ||
                    target.Module != constructor.Module)
                {
                    continue;
                }

                bool thisAlias;
                bool argumentAlias;
                if (isDelegateTarget)
                {
                    thisAlias = target.HasThis && ReceiverMayAliasConstructorThis(
                        currentState, GetReceiverKind(current, instruction, 1));
                    argumentAlias = IsCompilerGeneratedClosure(target);
                }
                else
                {
                    bool targetUsesScriptReceiver = reference.HasThis &&
                        IsSameOrBaseType(target.DeclaringType, constructor.DeclaringType);
                    thisAlias = targetUsesScriptReceiver && ReceiverMayAliasConstructorThis(
                        currentState, GetCallReceiverKind(current, instruction, reference));
                    argumentAlias = CallArgumentsMayAliasConstructorThis(
                        currentState, instruction, reference);
                }

                if (!thisAlias && !argumentAlias)
                {
                    continue;
                }

                reached.TryGetValue(target, out var prior);
                bool combinedThisAlias = prior.ThisAlias || thisAlias;
                bool combinedArgumentAlias = prior.ArgumentAlias || argumentAlias;
                if (combinedThisAlias == prior.ThisAlias &&
                    combinedArgumentAlias == prior.ArgumentAlias)
                {
                    continue;
                }

                reached[target] = (combinedThisAlias, combinedArgumentAlias);
                var next = new ConstructorHelperState(
                    target, combinedThisAlias, combinedArgumentAlias);
                pending.Push(next);
                yield return next;
            }
        }
    }

    private static bool CallArgumentsMayAliasConstructorThis(
        ConstructorHelperState state,
        Instruction callInstruction,
        MethodReference calledMethod)
    {
        for (int i = 0; i < calledMethod.Parameters.Count; i++)
        {
            int required = calledMethod.Parameters.Count - i;
            if (ReceiverMayAliasConstructorThis(
                state, GetReceiverKind(state.Method, callInstruction, required)))
            {
                return true;
            }
        }
        return false;
    }

    private static bool ReceiverMayAliasConstructorThis(
        ConstructorHelperState state,
        ReceiverKind receiver)
        => receiver switch
        {
            ReceiverKind.This => state.ThisIsConstructorThis,
            ReceiverKind.OtherArgument => state.ArgumentsMayContainConstructorThis,
            ReceiverKind.Unknown => state.ThisIsConstructorThis ||
                state.ArgumentsMayContainConstructorThis,
            _ => false,
        };

    private static bool IsCompilerGeneratedClosure(MethodDefinition method)
        => method.Name.Contains("b__", StringComparison.Ordinal) ||
           method.Name.Contains("g__", StringComparison.Ordinal);

    private sealed record ConstructorHelperState(
        MethodDefinition Method,
        bool ThisIsConstructorThis,
        bool ArgumentsMayContainConstructorThis);

    private static bool IsImmediatelyInvokedDelegateTarget(
        Instruction loadFunction)
    {
        for (Instruction? current = loadFunction.Next; current is not null; current = current.Next)
        {
            if ((current.OpCode == OpCodes.Call || current.OpCode == OpCodes.Callvirt) &&
                current.Operand is MethodReference reference && reference.Name == "Invoke")
            {
                return true;
            }
            if (current.OpCode == OpCodes.Stfld || current.OpCode == OpCodes.Stsfld ||
                current.OpCode.Code is Code.Stloc or Code.Stloc_0 or Code.Stloc_1 or
                    Code.Stloc_2 or Code.Stloc_3 or Code.Stloc_S ||
                IsFlowBreak(current.OpCode))
            {
                return false;
            }
        }
        return false;
    }

    private static bool IsSameOrBaseType(TypeDefinition candidate, TypeDefinition type)
    {
        for (TypeDefinition? current = type; current is not null;)
        {
            if (current == candidate)
            {
                return true;
            }

            try
            {
                current = current.BaseType?.Resolve();
            }
            catch (AssemblyResolutionException)
            {
                return false;
            }
        }
        return false;
    }

    private enum ReceiverKind
    {
        This,
        OtherArgument,
        Unknown,
    }

    private static bool IsThisFieldReceiver(MethodDefinition method, Instruction fieldInstruction)
        => GetFieldReceiverKind(method, fieldInstruction) == ReceiverKind.This;

    private static ReceiverKind GetFieldReceiverKind(
        MethodDefinition method,
        Instruction fieldInstruction)
    {
        int required = fieldInstruction.OpCode == OpCodes.Stfld ? 2 : 1;
        return GetReceiverKind(method, fieldInstruction, required);
    }

    private static ReceiverKind GetCallReceiverKind(
        MethodDefinition method,
        Instruction callInstruction,
        MethodReference calledMethod)
    {
        if (!calledMethod.HasThis)
        {
            return ReceiverKind.Unknown;
        }
        return GetReceiverKind(method, callInstruction, calledMethod.Parameters.Count + 1);
    }

    private static ReceiverKind GetReceiverKind(
        MethodDefinition method,
        Instruction consumer,
        int required)
    {
        for (Instruction? current = consumer.Previous; current is not null; current = current.Previous)
        {
            (int pops, int pushes) = StackDelta(current);
            if (pops == PopAllSentinel)
            {
                return ReceiverKind.Unknown;
            }
            if (pushes >= required)
            {
                if (current.OpCode == OpCodes.Ldarg_0)
                {
                    return method.IsStatic ? ReceiverKind.OtherArgument : ReceiverKind.This;
                }
                if (current.OpCode.Code is Code.Ldarg or Code.Ldarg_1 or Code.Ldarg_2 or
                    Code.Ldarg_3 or Code.Ldarg_S)
                {
                    return ReceiverKind.OtherArgument;
                }
                return ReceiverKind.Unknown;
            }
            required += pops - pushes;
            if (required <= 0)
            {
                return ReceiverKind.Unknown;
            }
        }
        return ReceiverKind.Unknown;
    }

    // ------------------------------------------------------------------
    // Managed-address proof and read/modify/write planning
    // ------------------------------------------------------------------

    private sealed record AddressToken(TypeReference ValueType, FieldReference[] Path)
    {
        public AddressToken Append(FieldReference field)
        {
            var path = new FieldReference[Path.Length + 1];
            Path.CopyTo(path, 0);
            path[^1] = field;
            return new AddressToken(field.FieldType, path);
        }
    }

    private sealed record ManagedAddressAnalysis(
        Instruction? Sink,
        List<FieldReference[]> WritePaths,
        Instruction? ErrorAt,
        string? Error)
    {
        public static ManagedAddressAnalysis Success(
            Instruction sink, List<FieldReference[]> writePaths)
            => new(sink, writePaths, null, null);

        public static ManagedAddressAnalysis Failure(Instruction at, string error)
            => new(null, new List<FieldReference[]>(), at, error);
    }

    private sealed record ScalarAddressRewrite(
        MethodDefinition Method,
        Instruction Address,
        WovenField Woven,
        ManagedAddressAnalysis Analysis);

    private sealed record ArrayAddressRewrite(
        MethodDefinition Method,
        Instruction FieldLoad,
        Instruction Address,
        WovenArrayField Woven,
        ManagedAddressAnalysis Analysis);

    private static List<ScalarAddressRewrite> PlanScalarAddressRewrites(
        List<MethodDefinition> methods,
        Dictionary<FieldDefinition, WovenField> plan)
    {
        var rewrites = new List<ScalarAddressRewrite>();
        var diagnostics = new List<string>();

        foreach (MethodDefinition method in methods)
        {
            HashSet<Instruction> boundaries = CollectBranchTargets(method);
            foreach (Instruction instruction in method.Body.Instructions)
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

                string? scalarPrefixError = RootPrefixError(
                    instruction, allowReadonly: false);
                if (HasVolatileModifier(definition.FieldType) || scalarPrefixError is not null)
                {
                    diagnostics.Add(ManagedAddressDiagnostic(
                        woven.DeclaringType,
                        woven.Field,
                        method,
                        instruction,
                        HasVolatileModifier(definition.FieldType)
                            ? "volatile access cannot be preserved by an ECS getter/setter"
                            : scalarPrefixError!));
                    continue;
                }

                if (instruction.OpCode != OpCodes.Ldflda)
                {
                    continue;
                }

                ManagedAddressAnalysis analysis = AnalyzeManagedAddressUse(
                    method, instruction, fieldReference.FieldType, boundaries);
                if (analysis.Error is not null)
                {
                    diagnostics.Add(ManagedAddressDiagnostic(
                        woven.DeclaringType,
                        woven.Field,
                        method,
                        analysis.ErrorAt ?? instruction,
                        analysis.Error));
                    continue;
                }

                rewrites.Add(new ScalarAddressRewrite(method, instruction, woven, analysis));
            }
        }

        ThrowManagedAddressDiagnostics(diagnostics);
        return rewrites;
    }

    private static List<ArrayAddressRewrite> PlanArrayAddressRewrites(
        List<MethodDefinition> methods,
        Dictionary<FieldDefinition, WovenArrayField> arrayPlan)
    {
        var rewrites = new List<ArrayAddressRewrite>();
        var diagnostics = new List<string>();

        foreach (MethodDefinition method in methods)
        {
            HashSet<Instruction> boundaries = CollectBranchTargets(method);
            foreach (Instruction instruction in method.Body.Instructions)
            {
                if (instruction.OpCode != OpCodes.Ldfld ||
                    instruction.Operand is not FieldReference fieldReference)
                {
                    continue;
                }

                FieldDefinition? definition = fieldReference.Resolve();
                if (definition is null ||
                    !arrayPlan.TryGetValue(definition, out WovenArrayField? woven))
                {
                    continue;
                }

                string? fieldPrefixError = RootPrefixError(
                    instruction, allowReadonly: false);
                if (HasVolatileModifier(definition.FieldType) || fieldPrefixError is not null)
                {
                    diagnostics.Add(ManagedAddressDiagnostic(
                        woven.DeclaringType,
                        woven.Field,
                        method,
                        instruction,
                        HasVolatileModifier(definition.FieldType)
                            ? "volatile array access cannot be preserved by native element helpers"
                            : fieldPrefixError!));
                    continue;
                }

                var ignored = new List<string>();
                (Instruction? consumer, ArrayAccess access) =
                    FindArrayConsumer(method, instruction, boundaries, ignored, woven);
                if (consumer is null || access != ArrayAccess.Address)
                {
                    continue;
                }

                string? addressPrefixError = RootPrefixError(
                    consumer, allowReadonly: true);
                if (addressPrefixError is not null)
                {
                    diagnostics.Add(ManagedAddressDiagnostic(
                        woven.DeclaringType,
                        woven.Field,
                        method,
                        consumer,
                        addressPrefixError));
                    continue;
                }

                if (boundaries.Contains(instruction) || boundaries.Contains(consumer) ||
                    PrefixChain(instruction).Any(boundaries.Contains) ||
                    PrefixChain(consumer).Any(boundaries.Contains))
                {
                    diagnostics.Add(ManagedAddressDiagnostic(
                        woven.DeclaringType,
                        woven.Field,
                        method,
                        consumer,
                        "array address root is entered through a control-flow boundary"));
                    continue;
                }

                if (!IsValueType(woven.ElementType))
                {
                    diagnostics.Add(ManagedAddressDiagnostic(
                        woven.DeclaringType,
                        woven.Field,
                        method,
                        consumer,
                        "managed references to reference-type array elements are not ECS-stable"));
                    continue;
                }

                ManagedAddressAnalysis analysis = AnalyzeManagedAddressUse(
                    method,
                    consumer,
                    woven.ElementType,
                    boundaries,
                    allowWholeValueMutableCalls:
                        woven.ElementKind == ElementMarshalKind.Aggregate);
                if (analysis.Error is not null)
                {
                    diagnostics.Add(ManagedAddressDiagnostic(
                        woven.DeclaringType,
                        woven.Field,
                        method,
                        analysis.ErrorAt ?? consumer,
                        analysis.Error));
                    continue;
                }
                if (PrefixChain(consumer).Any(prefix => prefix.OpCode == OpCodes.Readonly) &&
                    analysis.WritePaths.Count > 0)
                {
                    diagnostics.Add(ManagedAddressDiagnostic(
                        woven.DeclaringType,
                        woven.Field,
                        method,
                        consumer,
                        "readonly ldelema cannot be used by a writable ECS address region"));
                    continue;
                }

                string? identityHazard = FindArrayIdentityHazard(
                    method,
                    instruction,
                    analysis.Sink!,
                    definition);
                if (identityHazard is not null)
                {
                    diagnostics.Add(ManagedAddressDiagnostic(
                        woven.DeclaringType,
                        woven.Field,
                        method,
                        consumer,
                        identityHazard));
                    continue;
                }

                rewrites.Add(new ArrayAddressRewrite(
                    method, instruction, consumer, woven, analysis));
            }
        }

        ThrowManagedAddressDiagnostics(diagnostics);
        return rewrites;
    }

    private static ManagedAddressAnalysis AnalyzeManagedAddressUse(
        MethodDefinition method,
        Instruction root,
        TypeReference rootType,
        HashSet<Instruction> boundaries,
        bool allowWholeValueMutableCalls = false,
        bool allowReferenceValueConsumption = false)
    {
        var stack = new List<AddressToken?>
        {
            new AddressToken(rootType, System.Array.Empty<FieldReference>()),
        };
        var writePaths = new List<FieldReference[]>();

        for (Instruction? current = root.Next; current is not null; current = current.Next)
        {
            if (boundaries.Contains(current))
            {
                return ManagedAddressAnalysis.Failure(
                    current, "managed address reaches a control-flow or exception-region boundary");
            }

            if (allowReferenceValueConsumption && current.OpCode.Code == Code.Ret &&
                method.ReturnType is not ByReferenceType and not PointerType &&
                stack.Count == 1 && stack[0] is AddressToken returned &&
                !IsValueType(returned.ValueType))
            {
                return ManagedAddressAnalysis.Success(current, writePaths);
            }

            if (allowReferenceValueConsumption &&
                current.OpCode.Code is (Code.Brtrue or Code.Brtrue_S or Code.Brfalse or Code.Brfalse_S) &&
                stack.Count > 0 && stack[^1] is AddressToken tested &&
                !IsValueType(tested.ValueType))
            {
                stack.RemoveAt(stack.Count - 1);
                if (!stack.Any(value => value is not null))
                {
                    return ManagedAddressAnalysis.Success(current, writePaths);
                }
                return ManagedAddressAnalysis.Failure(
                    current,
                    "aggregate reference branches while another alias remains live");
            }

            if (IsFlowBreak(current.OpCode))
            {
                string reason = current.OpCode.Code == Code.Ret
                    ? "managed address is returned by reference or remains live at return"
                    : "managed address remains live across control flow";
                return ManagedAddressAnalysis.Failure(current, reason);
            }

            if (current.OpCode == OpCodes.Dup)
            {
                if (stack.Count == 0)
                {
                    return ManagedAddressAnalysis.Failure(
                        current, "stack proof lost the managed-address value before dup");
                }
                stack.Add(stack[^1]);
                continue;
            }

            int pops = PopCount(current);
            if (pops == PopAllSentinel)
            {
                return ManagedAddressAnalysis.Failure(
                    current, "managed address is cleared by a stack-emptying instruction");
            }

            var popped = new List<AddressToken?>(pops);
            for (int i = 0; i < pops; i++)
            {
                int last = stack.Count - 1;
                if (last >= 0)
                {
                    popped.Add(stack[last]);
                    stack.RemoveAt(last);
                }
                else
                {
                    popped.Add(null);
                }
            }

            if (!popped.Any(value => value is not null))
            {
                PushUnknown(stack, PushCount(current));
                continue;
            }

            string? prefixError = AddressPrefixError(current);
            if (prefixError is not null)
            {
                return ManagedAddressAnalysis.Failure(current, prefixError);
            }

            bool pushesAddress = false;
            AddressToken? pushedAddress = null;
            bool writesAddress = false;
            string? error = null;

            switch (current.OpCode.Code)
            {
                case Code.Ldflda:
                    if (popped.Count != 1 || popped[0] is not AddressToken fieldOwner ||
                        current.Operand is not FieldReference nestedField || nestedField.Resolve()?.IsStatic == true)
                    {
                        error = "nested ldflda does not consume exactly one proven value-field address";
                        break;
                    }
                    pushedAddress = fieldOwner.Append(nestedField);
                    pushesAddress = true;
                    break;

                case Code.Ldfld:
                    if (popped.Count != 1 || popped[0] is not AddressToken loadedOwner ||
                        current.Operand is not FieldReference loadedField)
                    {
                        error = "ldfld consumes the managed address in an unproven stack position";
                    }
                    else if (allowWholeValueMutableCalls &&
                        CanCarryAggregateMutation(loadedField.FieldType))
                    {
                        pushedAddress = loadedOwner.Append(loadedField);
                        pushesAddress = true;
                    }
                    break;

                case Code.Stfld:
                    if (popped.Count != 2 || popped[1] is not AddressToken storeOwner ||
                        popped[0] is not null || current.Operand is not FieldReference storedField ||
                        storedField.Resolve()?.IsStatic == true)
                    {
                        error = "stfld does not use the proven managed address solely as its value-type receiver";
                        break;
                    }
                    writePaths.Add(storeOwner.Append(storedField).Path);
                    writesAddress = true;
                    break;

                case Code.Ldobj:
                case Code.Ldind_I:
                case Code.Ldind_I1:
                case Code.Ldind_I2:
                case Code.Ldind_I4:
                case Code.Ldind_I8:
                case Code.Ldind_U1:
                case Code.Ldind_U2:
                case Code.Ldind_U4:
                case Code.Ldind_R4:
                case Code.Ldind_R8:
                case Code.Ldind_Ref:
                    if (popped.Count != 1 || popped[0] is null)
                    {
                        error = "indirect read consumes the managed address in an unproven stack position";
                    }
                    break;

                case Code.Initobj:
                    if (popped.Count != 1 || popped[0] is not AddressToken initTarget)
                    {
                        error = "initobj target is not the proven managed address";
                        break;
                    }
                    writePaths.Add(initTarget.Path);
                    writesAddress = true;
                    break;

                case Code.Stobj:
                case Code.Stind_I:
                case Code.Stind_I1:
                case Code.Stind_I2:
                case Code.Stind_I4:
                case Code.Stind_I8:
                case Code.Stind_R4:
                case Code.Stind_R8:
                case Code.Stind_Ref:
                    if (popped.Count != 2 || popped[1] is not AddressToken indirectTarget ||
                        popped[0] is not null)
                    {
                        error = "indirect store does not use the proven managed address solely as its destination";
                        break;
                    }
                    writePaths.Add(indirectTarget.Path);
                    writesAddress = true;
                    break;

                case Code.Ldelema:
                    if (!allowWholeValueMutableCalls || popped.Count != 2 ||
                        popped[1] is not AddressToken arrayOwner || popped[0] is not null ||
                        arrayOwner.ValueType is not ArrayType arrayType)
                    {
                        error = "ldelema does not consume a proven aggregate array and scalar index";
                        break;
                    }
                    pushedAddress = new AddressToken(arrayType.ElementType, arrayOwner.Path);
                    pushesAddress = true;
                    break;

                case Code.Stelem_I:
                case Code.Stelem_I1:
                case Code.Stelem_I2:
                case Code.Stelem_I4:
                case Code.Stelem_I8:
                case Code.Stelem_R4:
                case Code.Stelem_R8:
                case Code.Stelem_Ref:
                case Code.Stelem_Any:
                    if (!allowWholeValueMutableCalls || popped.Count != 3 ||
                        popped[2] is not AddressToken arrayStore ||
                        popped[1] is not null || popped[0] is not null)
                    {
                        error = "array element store does not use the proven aggregate collection receiver";
                        break;
                    }
                    writePaths.Add(arrayStore.Path);
                    writesAddress = true;
                    break;

                case Code.Call:
                case Code.Callvirt:
                    error = AnalyzeReadonlyAddressCall(current, popped);
                    if (allowWholeValueMutableCalls &&
                        current.Operand is MethodReference aliasCall &&
                        AggregateCallReturnsMutationCarrier(aliasCall) &&
                        AggregateCallConsumesTokenReceiver(aliasCall, popped))
                    {
                        error = $"aggregate instance call '{aliasCall.FullName}' returns a mutable " +
                            "aggregate alias whose subsequent use cannot be proven to write back";
                    }
                    if (allowWholeValueMutableCalls && error is not null &&
                        current.Operand is MethodReference valueCall &&
                        AggregateTokensAreValueArguments(valueCall, popped))
                    {
                        error = null;
                    }
                    if (allowWholeValueMutableCalls && error is not null &&
                        error.StartsWith("mutable instance call '", System.StringComparison.Ordinal) &&
                        current.Operand is MethodReference mutableCall)
                    {
                        int receiverIndex = mutableCall.Parameters.Count;
                        if (mutableCall.HasThis && receiverIndex < popped.Count &&
                            popped[receiverIndex] is AddressToken mutableReceiver)
                        {
                            if (!IsKnownNonMutatingAggregateCall(mutableCall))
                            {
                                writePaths.Add(mutableReceiver.Path);
                                writesAddress = true;
                            }
                            error = null;
                        }
                    }
                    break;

                case Code.Pop:
                    if (allowReferenceValueConsumption && popped.Count == 1 &&
                        popped[0] is AddressToken discarded && !IsValueType(discarded.ValueType))
                    {
                        break;
                    }
                    error = "managed address is discarded instead of completing a bounded leaf read or write";
                    break;

                case Code.Ceq:
                case Code.Cgt:
                case Code.Cgt_Un:
                    if (!allowReferenceValueConsumption || popped.Any(value =>
                            value is AddressToken compared && IsValueType(compared.ValueType)))
                    {
                        error = $"opcode '{current.OpCode.Name}' consumes the managed address in an unsupported shape";
                    }
                    break;

                case Code.Stloc:
                case Code.Stloc_0:
                case Code.Stloc_1:
                case Code.Stloc_2:
                case Code.Stloc_3:
                case Code.Stloc_S:
                    error = "managed address escapes into a byref local";
                    break;

                case Code.Starg:
                case Code.Starg_S:
                    error = "managed address is forwarded through a byref argument";
                    break;

                case Code.Cpobj:
                case Code.Cpblk:
                case Code.Initblk:
                    error = $"raw memory operation '{current.OpCode.Name}' cannot preserve ECS leaf writeback";
                    break;

                case Code.Conv_I:
                case Code.Conv_U:
                case Code.Calli:
                case Code.Localloc:
                case Code.Mkrefany:
                case Code.Refanyval:
                case Code.Refanytype:
                    error = $"unsafe managed-address operation '{current.OpCode.Name}' escapes native ECS storage";
                    break;

                default:
                    error = $"opcode '{current.OpCode.Name}' consumes the managed address in an unsupported shape";
                    break;
            }

            if (error is not null)
            {
                return ManagedAddressAnalysis.Failure(current, error);
            }

            if (pushesAddress)
            {
                stack.Add(pushedAddress);
            }
            else
            {
                PushUnknown(stack, PushCount(current));
            }

            if (writesAddress && stack.Any(value => value is not null))
            {
                return ManagedAddressAnalysis.Failure(
                    current,
                    "a managed-address write occurs while another alias remains live; " +
                    "split the mutations into separate value assignments");
            }

            if (!stack.Any(value => value is not null))
            {
                return ManagedAddressAnalysis.Success(current, writePaths);
            }
        }

        return ManagedAddressAnalysis.Failure(
            root, "managed address is never fully consumed in the method body");
    }

    private static bool CanCarryAggregateMutation(TypeReference type)
    {
        if (ScalarTagForType(type) is not null || type.FullName == StringFullName ||
            type is GenericInstanceType asset && asset.ElementType.FullName == AssetRefOpenTypeName ||
            type is GenericInstanceType nullable &&
            nullable.ElementType.FullName == "System.Nullable`1" ||
            InheritsFrom(type, NodeFullName) ||
            InheritsFrom(type, ComponentFullName))
        {
            return false;
        }
        if (type is ArrayType)
        {
            return true;
        }
        TypeDefinition? definition = SafeResolve(type);
        if (definition is null || definition.IsEnum)
        {
            return false;
        }
        return definition.IsSerializable || type is GenericInstanceType generic &&
            generic.ElementType.FullName is ListOpenTypeFullName or DictionaryOpenTypeFullName or
                HashSetOpenTypeFullName;
    }

    private static bool IsKnownNonMutatingAggregateCall(MethodReference method)
    {
        if (IsProvablyReadOnlyAggregateGetter(method))
        {
            return true;
        }
        string declaringType = method.DeclaringType is GenericInstanceType generic
            ? generic.ElementType.FullName
            : method.DeclaringType.FullName;
        if (declaringType is not (ListOpenTypeFullName or DictionaryOpenTypeFullName or
            HashSetOpenTypeFullName))
        {
            return false;
        }
        return method.Name.StartsWith("get_", System.StringComparison.Ordinal) ||
               method.Name is "Contains" or "ContainsKey" or "TryGetValue" or
                   "GetValueOrDefault" or "GetEnumerator" or "CopyTo" or "IndexOf";
    }

    private static bool IsProvablyReadOnlyAggregateGetter(MethodReference method)
    {
        if (!method.HasThis || !method.Name.StartsWith("get_", System.StringComparison.Ordinal))
        {
            return false;
        }
        if (AggregateCallReturnsMutationCarrier(method))
        {
            return false;
        }
        MethodDefinition? target;
        try
        {
            target = method.Resolve();
        }
        catch (AssemblyResolutionException)
        {
            return false;
        }
        if (target?.HasBody != true)
        {
            return false;
        }
        foreach (Instruction instruction in target.Body.Instructions)
        {
            if (instruction.OpCode.Code is Code.Stfld or Code.Stsfld or Code.Stobj or
                Code.Initobj or Code.Cpobj or Code.Cpblk or Code.Initblk or Code.Stind_I or
                Code.Stind_I1 or Code.Stind_I2 or Code.Stind_I4 or Code.Stind_I8 or Code.Stind_R4 or
                Code.Stind_R8 or Code.Stind_Ref or Code.Call or Code.Callvirt or Code.Calli or
                Code.Newobj or Code.Throw or Code.Rethrow)
            {
                return false;
            }
        }
        return true;
    }

    private static bool AggregateCallReturnsMutationCarrier(MethodReference method)
        => AggregateReturnTypeIsMutationCarrier(CloseAggregateCallReturnType(method));

    private static bool AggregateReturnTypeIsMutationCarrier(TypeReference type)
    {
        if (type is ByReferenceType or PointerType || IsByRefLike(type))
        {
            return true;
        }
        if (type.FullName == "System.Void" || ScalarTagForType(type) is not null ||
            type is GenericInstanceType asset &&
            asset.ElementType.FullName == AssetRefOpenTypeName ||
            InheritsFrom(type, NodeFullName) ||
            InheritsFrom(type, ComponentFullName))
        {
            return false;
        }
        if (type is GenericInstanceType nullable &&
            nullable.ElementType.FullName == "System.Nullable`1" &&
            nullable.GenericArguments.Count == 1)
        {
            return AggregateReturnTypeIsMutationCarrier(nullable.GenericArguments[0]);
        }
        return true;
    }

    private static TypeReference CloseAggregateCallReturnType(MethodReference method)
    {
        TypeReference returnType = method.ReturnType;
        if (method is GenericInstanceMethod genericMethod)
        {
            returnType = CloseAggregateMethodGenericType(
                returnType,
                genericMethod.GenericArguments,
                returnType.Module);
        }
        TypeDefinition? owner = SafeResolve(method.DeclaringType);
        if (owner is null || method.DeclaringType is not GenericInstanceType)
        {
            return returnType;
        }
        return CloseAggregateFieldType(
            returnType.Module,
            returnType,
            owner,
            method.DeclaringType);
    }

    private static TypeReference CloseAggregateMethodGenericType(
        TypeReference type,
        IList<TypeReference> arguments,
        ModuleDefinition module)
    {
        if (type is GenericParameter parameter &&
            parameter.Type == GenericParameterType.Method &&
            parameter.Position < arguments.Count)
        {
            return module.ImportReference(arguments[parameter.Position]);
        }
        if (type is ArrayType array)
        {
            return new ArrayType(
                CloseAggregateMethodGenericType(array.ElementType, arguments, module),
                array.Rank);
        }
        if (type is ByReferenceType byReference)
        {
            return new ByReferenceType(
                CloseAggregateMethodGenericType(byReference.ElementType, arguments, module));
        }
        if (type is PointerType pointer)
        {
            return new PointerType(
                CloseAggregateMethodGenericType(pointer.ElementType, arguments, module));
        }
        if (type is GenericInstanceType generic)
        {
            var result = new GenericInstanceType(module.ImportReference(generic.ElementType));
            foreach (TypeReference argument in generic.GenericArguments)
            {
                result.GenericArguments.Add(
                    CloseAggregateMethodGenericType(argument, arguments, module));
            }
            return result;
        }
        return module.ImportReference(type);
    }

    private static bool AggregateCallConsumesTokenReceiver(
        MethodReference method,
        IReadOnlyList<AddressToken?> popped)
    {
        int receiverIndex = method.Parameters.Count;
        return method.HasThis && receiverIndex < popped.Count &&
               popped[receiverIndex] is not null;
    }

    private static bool AggregateTokensAreValueArguments(
        MethodReference method,
        IReadOnlyList<AddressToken?> popped)
    {
        bool found = false;
        for (int parameterIndex = 0; parameterIndex < method.Parameters.Count; parameterIndex++)
        {
            int poppedIndex = method.Parameters.Count - 1 - parameterIndex;
            if (poppedIndex >= popped.Count || popped[poppedIndex] is null)
            {
                continue;
            }
            if (popped[poppedIndex] is AddressToken argument &&
                !IsValueType(argument.ValueType))
            {
                return false;
            }
            if (method.Parameters[parameterIndex].ParameterType is ByReferenceType or PointerType)
            {
                return false;
            }
            found = true;
        }
        int receiverIndex = method.Parameters.Count;
        if (method.HasThis && receiverIndex < popped.Count && popped[receiverIndex] is not null)
        {
            return false;
        }
        return found;
    }

    private static string? AnalyzeReadonlyAddressCall(
        Instruction call,
        List<AddressToken?> popped)
    {
        if (call.Operand is not MethodReference called)
        {
            return "managed address is consumed by a call with no resolvable method operand";
        }

        string declaringName = called.DeclaringType.FullName;
        if (declaringName == "System.Threading.Interlocked")
        {
            return $"atomic operation '{called.FullName}' cannot be preserved across native ECS storage";
        }
        if (declaringName == "System.Threading.Volatile")
        {
            return $"volatile operation '{called.FullName}' cannot be preserved across native ECS storage";
        }
        if (declaringName is "System.Runtime.CompilerServices.Unsafe" or
            "System.Runtime.InteropServices.MemoryMarshal" or
            CollectionsMarshalFullName)
        {
            return $"unsafe ref operation '{called.FullName}' would expose native ECS storage";
        }
        if (called.ReturnType is ByReferenceType or PointerType || IsByRefLike(called.ReturnType))
        {
            return $"call '{called.FullName}' returns a value that can carry the managed address";
        }

        int parameterCount = called.Parameters.Count;
        for (int parameterIndex = 0; parameterIndex < parameterCount; parameterIndex++)
        {
            int poppedIndex = parameterCount - 1 - parameterIndex;
            if (poppedIndex < popped.Count && popped[poppedIndex] is not null)
            {
                return $"managed address is passed as ref/out/in parameter {parameterIndex + 1} " +
                    $"to '{called.FullName}'";
            }
        }

        int receiverIndex = parameterCount;
        AddressToken? receiver = called.HasThis && receiverIndex < popped.Count
            ? popped[receiverIndex]
            : null;
        for (int i = 0; i < popped.Count; i++)
        {
            if (popped[i] is not null && i != receiverIndex)
            {
                return $"call '{called.FullName}' consumes the managed address in an unproven position";
            }
        }
        if (receiver is null)
        {
            return $"call '{called.FullName}' does not use the managed address as a readonly value receiver";
        }

        MethodDefinition? target = ResolveReadonlyCallTarget(called, receiver.ValueType);
        if (target is null || !HasIsReadOnlyAttribute(target) &&
            !HasIsReadOnlyAttribute(target.DeclaringType))
        {
            return $"mutable instance call '{called.FullName}' has no provable leaf write set; " +
                "copy the whole value to a local, mutate it, then assign it back";
        }

        return null;
    }

    private static MethodDefinition? ResolveReadonlyCallTarget(
        MethodReference called,
        TypeReference receiverType)
    {
        MethodReference signature = called is GenericInstanceMethod generic
            ? generic.ElementMethod
            : called;

        try
        {
            MethodDefinition? resolved = called.Resolve();
            if (resolved is not null && MethodSignatureMatches(resolved, signature))
            {
                return resolved;
            }
        }
        catch (AssemblyResolutionException)
        {
        }

        TypeDefinition? receiver = SafeResolve(receiverType);
        if (receiver is not null)
        {
            MethodDefinition? concrete = receiver.Methods.FirstOrDefault(candidate =>
                MethodSignatureMatches(candidate, signature));
            if (concrete is not null)
            {
                return concrete;
            }
        }

        return null;
    }

    private static bool MethodSignatureMatches(
        MethodDefinition candidate,
        MethodReference signature)
    {
        return candidate.Name == signature.Name &&
            candidate.HasThis == signature.HasThis &&
            candidate.GenericParameters.Count == signature.GenericParameters.Count &&
            candidate.Parameters.Count == signature.Parameters.Count &&
            SignatureShape(candidate.ReturnType, candidate.DeclaringType) ==
                SignatureShape(signature.ReturnType, signature.DeclaringType) &&
            candidate.Parameters.Select(parameter => SignatureShape(
                    parameter.ParameterType, candidate.DeclaringType))
                .SequenceEqual(
                    signature.Parameters.Select(parameter => SignatureShape(
                        parameter.ParameterType, signature.DeclaringType)),
                    System.StringComparer.Ordinal);
    }

    private static bool HasIsReadOnlyAttribute(ICustomAttributeProvider provider)
        => provider.HasCustomAttributes && provider.CustomAttributes.Any(attribute =>
            attribute.AttributeType.FullName ==
                "System.Runtime.CompilerServices.IsReadOnlyAttribute");

    private static bool IsByRefLike(TypeReference type)
    {
        TypeDefinition? definition = SafeResolve(type);
        return definition is not null && definition.HasCustomAttributes &&
            definition.CustomAttributes.Any(attribute =>
                attribute.AttributeType.FullName ==
                    "System.Runtime.CompilerServices.IsByRefLikeAttribute");
    }

    private static bool IsValueType(TypeReference type)
        => type.IsValueType || SafeResolve(type)?.IsValueType == true;

    private static bool HasVolatileModifier(TypeReference type)
    {
        for (TypeReference? current = type; current is TypeSpecification specification;
             current = specification.ElementType)
        {
            if (current is RequiredModifierType required &&
                required.ModifierType.FullName ==
                    "System.Runtime.CompilerServices.IsVolatile")
            {
                return true;
            }
        }
        return false;
    }

    private static string? AddressPrefixError(Instruction instruction)
    {
        foreach (Instruction prefix in PrefixChain(instruction))
        {
            string? error = prefix.OpCode.Code switch
            {
                Code.Volatile => "volatile prefix cannot be preserved by ECS read/modify/write lowering",
                Code.Unaligned => "unaligned managed-address access cannot be preserved by ECS read/modify/write lowering",
                Code.Tail => "tail call cannot carry an ECS-backed managed address",
                Code.Readonly => "readonly managed-address prefix is not valid for a writable ECS scratch value",
                Code.No => "no-check prefix cannot be preserved by ECS read/modify/write lowering",
                _ => null,
            };
            if (error is not null)
            {
                return error;
            }
        }
        return null;
    }

    private static string? RootPrefixError(Instruction instruction, bool allowReadonly)
    {
        foreach (Instruction prefix in PrefixChain(instruction))
        {
            if (allowReadonly && prefix.OpCode == OpCodes.Readonly)
            {
                continue;
            }

            return prefix.OpCode.Code switch
            {
                Code.Volatile => "volatile prefix on a rewritten ECS address root cannot be preserved",
                Code.Unaligned => "unaligned prefix on a rewritten ECS address root cannot be preserved",
                Code.Readonly => "readonly prefix is not valid on this rewritten ECS address root",
                Code.No => "no-check prefix on ldelema cannot be preserved by ECS bounds checks",
                _ => $"prefix '{prefix.OpCode.Name}' on a rewritten ECS address root is unsupported",
            };
        }
        return null;
    }

    private static List<Instruction> PrefixChain(Instruction instruction)
    {
        var prefixes = new List<Instruction>();
        for (Instruction? current = instruction.Previous;
             current is not null && current.OpCode.OpCodeType == OpCodeType.Prefix;
             current = current.Previous)
        {
            prefixes.Add(current);
        }
        prefixes.Reverse();
        return prefixes;
    }

    private static string? FindArrayIdentityHazard(
        MethodDefinition method,
        Instruction root,
        Instruction sink,
        FieldDefinition arrayField)
    {
        var visited = new HashSet<MethodDefinition>();
        for (Instruction? current = root.Next; current is not null; current = current.Next)
        {
            if (IsStoreToField(current, arrayField))
            {
                return $"the address region replaces array field '{arrayField.FullName}' after " +
                    "capturing it; native ECS storage cannot represent the old array identity";
            }

            if (current.OpCode.Code == Code.Calli)
            {
                return "an indirect call may replace the captured array before address writeback";
            }

            if (current.OpCode.Code is Code.Call or Code.Callvirt &&
                current.Operand is MethodReference called)
            {
                MethodDefinition? target = TryResolveMethod(called);
                if (target is null)
                {
                    return $"unresolved call '{called.FullName}' may replace the captured array " +
                        "before address writeback";
                }
                if (target.IsVirtual && !target.IsFinal && !target.DeclaringType.IsSealed)
                {
                    return $"virtual call '{called.FullName}' may replace the captured array " +
                        "before address writeback";
                }

                if (target.Module != method.Module)
                {
                    return $"unproven external call '{called.FullName}' may replace array field " +
                        $"'{arrayField.FullName}' after it was captured";
                }

                if (MethodCanReplaceArrayField(target, arrayField, visited))
                {
                    return $"call '{called.FullName}' may replace array field " +
                        $"'{arrayField.FullName}' after it was captured";
                }
            }

            if (current == sink)
            {
                break;
            }
        }
        return null;
    }

    private static bool MethodCanReplaceArrayField(
        MethodDefinition method,
        FieldDefinition arrayField,
        HashSet<MethodDefinition> visited)
    {
        if (!method.HasBody)
        {
            return true;
        }
        if (!visited.Add(method))
        {
            return false;
        }

        foreach (Instruction instruction in method.Body.Instructions)
        {
            if (IsStoreToField(instruction, arrayField))
            {
                return true;
            }

            if (instruction.OpCode.Code == Code.Calli)
            {
                return true;
            }

            if (instruction.OpCode.Code is not (Code.Call or Code.Callvirt) ||
                instruction.Operand is not MethodReference called)
            {
                continue;
            }

            MethodDefinition? target = TryResolveMethod(called);
            if (target is null)
            {
                return true;
            }
            if (target.IsVirtual && !target.IsFinal && !target.DeclaringType.IsSealed)
            {
                return true;
            }
            if (target.Module != method.Module)
            {
                return true;
            }
            if (MethodCanReplaceArrayField(target, arrayField, visited))
            {
                return true;
            }
        }
        return false;
    }

    private static bool IsStoreToField(
        Instruction instruction,
        FieldDefinition expected)
    {
        if (instruction.OpCode != OpCodes.Stfld ||
            instruction.Operand is not FieldReference field)
        {
            return false;
        }

        try
        {
            return field.Resolve() == expected || field.FullName == expected.FullName;
        }
        catch (AssemblyResolutionException)
        {
            return field.FullName == expected.FullName;
        }
    }

    private static MethodDefinition? TryResolveMethod(MethodReference method)
    {
        try
        {
            return method.Resolve();
        }
        catch (AssemblyResolutionException)
        {
            return null;
        }
    }

    private static void PushUnknown(List<AddressToken?> stack, int count)
    {
        for (int i = 0; i < count; i++)
        {
            stack.Add(null);
        }
    }

    private static string ManagedAddressDiagnostic(
        TypeDefinition declaringType,
        FieldDefinition field,
        MethodDefinition method,
        Instruction at,
        string reason)
        => $"  cannot weave managed-address use rooted at ldflda/ldelema for " +
           $"'{declaringType.FullName}.{field.Name}' in '{method.FullName}' at IL_{at.Offset:x4}: " +
           $"{reason}";

    private static void ThrowManagedAddressDiagnostics(List<string> diagnostics)
    {
        if (diagnostics.Count == 0)
        {
            return;
        }

        throw new WeaverException(
            "a managed address into an ECS-backed serialized field cannot be woven safely. Acacia " +
            "supports only a non-escaping leaf read/modify/write within one basic block. Copy the value " +
            "to a local, mutate it, then assign it back. Sites:\n" +
            string.Join("\n", diagnostics));
    }

    private static void ApplyScalarAddressRewrite(ScalarAddressRewrite rewrite)
    {
        MethodDefinition method = rewrite.Method;
        ILProcessor il = method.Body.GetILProcessor();
        var fieldReference = (FieldReference)rewrite.Address.Operand;
        var owner = new VariableDefinition(
            method.Module.ImportReference(fieldReference.DeclaringType));
        var scratch = new VariableDefinition(
            method.Module.ImportReference(rewrite.Woven.Field.FieldType));
        method.Body.Variables.Add(owner);
        method.Body.Variables.Add(scratch);
        method.Body.InitLocals = true;

        rewrite.Address.OpCode = OpCodes.Stloc;
        rewrite.Address.Operand = owner;
        InsertAfterInOrder(
            il,
            rewrite.Address,
            il.Create(OpCodes.Ldloc, owner),
            il.Create(OpCodes.Call, rewrite.Woven.Getter),
            il.Create(OpCodes.Stloc, scratch),
            il.Create(OpCodes.Ldloca, scratch));

        EmitScalarWriteback(il, rewrite, owner, scratch);
    }

    private static void EmitScalarWriteback(
        ILProcessor il,
        ScalarAddressRewrite rewrite,
        VariableDefinition owner,
        VariableDefinition scratch)
    {
        List<FieldReference[]> paths = rewrite.Analysis.WritePaths;
        if (paths.Count == 0)
        {
            return;
        }

        var instructions = new List<Instruction>();
        if (paths.Any(path => path.Length == 0))
        {
            instructions.Add(il.Create(OpCodes.Ldloc, owner));
            instructions.Add(il.Create(OpCodes.Ldloc, scratch));
            instructions.Add(il.Create(OpCodes.Call, rewrite.Woven.Setter));
        }
        else
        {
            var latest = new VariableDefinition(
                rewrite.Method.Module.ImportReference(rewrite.Woven.Field.FieldType));
            rewrite.Method.Body.Variables.Add(latest);
            instructions.Add(il.Create(OpCodes.Ldloc, owner));
            instructions.Add(il.Create(OpCodes.Call, rewrite.Woven.Getter));
            instructions.Add(il.Create(OpCodes.Stloc, latest));
            foreach (FieldReference[] path in paths)
            {
                AppendLeafPatch(instructions, il, latest, scratch, path);
            }
            instructions.Add(il.Create(OpCodes.Ldloc, owner));
            instructions.Add(il.Create(OpCodes.Ldloc, latest));
            instructions.Add(il.Create(OpCodes.Call, rewrite.Woven.Setter));
        }

        InsertAfterInOrder(il, rewrite.Analysis.Sink!, instructions.ToArray());
    }

    private static void ApplyArrayAddressRewrite(ArrayAddressRewrite rewrite)
    {
        MethodDefinition method = rewrite.Method;
        ILProcessor il = method.Body.GetILProcessor();
        var fieldReference = (FieldReference)rewrite.FieldLoad.Operand;
        var owner = new VariableDefinition(
            method.Module.ImportReference(fieldReference.DeclaringType));
        var index = new VariableDefinition(method.Module.TypeSystem.Int32);
        var scratch = new VariableDefinition(
            method.Module.ImportReference(rewrite.Woven.ElementType));
        method.Body.Variables.Add(owner);
        method.Body.Variables.Add(index);
        method.Body.Variables.Add(scratch);
        method.Body.InitLocals = true;

        // Keep the script receiver on the evaluation stack while the original
        // index expression runs. The ldelema site then captures index and owner
        // exactly once before materializing the native element into scratch.
        rewrite.FieldLoad.OpCode = OpCodes.Nop;
        rewrite.FieldLoad.Operand = null;
        foreach (Instruction prefix in PrefixChain(rewrite.Address))
        {
            prefix.OpCode = OpCodes.Nop;
            prefix.Operand = null;
        }
        rewrite.Address.OpCode = OpCodes.Stloc;
        rewrite.Address.Operand = index;
        InsertAfterInOrder(
            il,
            rewrite.Address,
            il.Create(OpCodes.Stloc, owner),
            il.Create(OpCodes.Ldloc, owner),
            il.Create(OpCodes.Ldloc, index),
            il.Create(OpCodes.Call, rewrite.Woven.Getter),
            il.Create(OpCodes.Stloc, scratch),
            il.Create(OpCodes.Ldloca, scratch));

        EmitArrayWriteback(il, rewrite, owner, index, scratch);
    }

    private static void EmitArrayWriteback(
        ILProcessor il,
        ArrayAddressRewrite rewrite,
        VariableDefinition owner,
        VariableDefinition index,
        VariableDefinition scratch)
    {
        List<FieldReference[]> paths = rewrite.Analysis.WritePaths;
        if (paths.Count == 0)
        {
            return;
        }

        var instructions = new List<Instruction>();
        if (paths.Any(path => path.Length == 0))
        {
            instructions.Add(il.Create(OpCodes.Ldloc, owner));
            instructions.Add(il.Create(OpCodes.Ldloc, index));
            instructions.Add(il.Create(OpCodes.Ldloc, scratch));
            instructions.Add(il.Create(OpCodes.Call, rewrite.Woven.Setter));
        }
        else
        {
            var latest = new VariableDefinition(
                rewrite.Method.Module.ImportReference(rewrite.Woven.ElementType));
            rewrite.Method.Body.Variables.Add(latest);
            instructions.Add(il.Create(OpCodes.Ldloc, owner));
            instructions.Add(il.Create(OpCodes.Ldloc, index));
            instructions.Add(il.Create(OpCodes.Call, rewrite.Woven.Getter));
            instructions.Add(il.Create(OpCodes.Stloc, latest));
            foreach (FieldReference[] path in paths)
            {
                AppendLeafPatch(instructions, il, latest, scratch, path);
            }
            instructions.Add(il.Create(OpCodes.Ldloc, owner));
            instructions.Add(il.Create(OpCodes.Ldloc, index));
            instructions.Add(il.Create(OpCodes.Ldloc, latest));
            instructions.Add(il.Create(OpCodes.Call, rewrite.Woven.Setter));
        }

        InsertAfterInOrder(il, rewrite.Analysis.Sink!, instructions.ToArray());
    }

    private static void AppendLeafPatch(
        List<Instruction> instructions,
        ILProcessor il,
        VariableDefinition latest,
        VariableDefinition scratch,
        FieldReference[] path)
    {
        if (path.Length == 0)
        {
            throw new WeaverException("an empty leaf path was routed to leaf patch emission");
        }

        instructions.Add(il.Create(OpCodes.Ldloca, latest));
        for (int i = 0; i < path.Length - 1; i++)
        {
            instructions.Add(il.Create(OpCodes.Ldflda, path[i]));
        }

        instructions.Add(il.Create(OpCodes.Ldloca, scratch));
        for (int i = 0; i < path.Length - 1; i++)
        {
            instructions.Add(il.Create(OpCodes.Ldflda, path[i]));
        }
        instructions.Add(il.Create(OpCodes.Ldfld, path[^1]));
        instructions.Add(il.Create(OpCodes.Stfld, path[^1]));
    }

    private static Instruction InsertAfterInOrder(
        ILProcessor il,
        Instruction anchor,
        params Instruction[] instructions)
    {
        Instruction current = anchor;
        foreach (Instruction instruction in instructions)
        {
            il.InsertAfter(current, instruction);
            current = instruction;
        }
        return current;
    }

    private static void RewriteFieldAccess(
        List<MethodDefinition> methods,
        Dictionary<FieldDefinition, WovenField> plan,
        List<ScalarAddressRewrite> addressRewrites)
    {
        var rewritesByMethod = addressRewrites
            .GroupBy(rewrite => rewrite.Method)
            .ToDictionary(group => group.Key, group => group.ToList());

        foreach (MethodDefinition method in methods)
        {
            bool isConstructor = method.IsConstructor && !method.IsStatic;
            ILProcessor il = method.Body.GetILProcessor();

            if (rewritesByMethod.TryGetValue(method, out List<ScalarAddressRewrite>? rewrites))
            {
                foreach (ScalarAddressRewrite rewrite in rewrites)
                {
                    ApplyScalarAddressRewrite(rewrite);
                }
            }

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
                    if (isConstructor && method.DeclaringType == woven.Field.DeclaringType &&
                        IsThisFieldReceiver(method, instruction))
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
            }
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
        Address,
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
    /// constructor, like a scalar field initializer). Proven bounded
    /// <c>ldelema</c> regions are reserved and lowered before this pass; any other
    /// shape — the whole array escaping or the reference living across control flow
    /// — is a loud, actionable error naming the type, field, method, and IL offset.
    /// </summary>
    private static void RewriteArrayFieldAccess(
        List<MethodDefinition> methods,
        Dictionary<FieldDefinition, WovenArrayField> arrayPlan,
        List<ArrayAddressRewrite> addressRewrites)
    {
        if (arrayPlan.Count == 0)
        {
            return;
        }

        var escapes = new List<string>();
        var rewritesByMethod = addressRewrites
            .GroupBy(rewrite => rewrite.Method)
            .ToDictionary(group => group.Key, group => group.ToList());

        foreach (MethodDefinition method in methods)
        {
            bool isConstructor = method.IsConstructor && !method.IsStatic;
            ILProcessor il = method.Body.GetILProcessor();
            HashSet<Instruction> branchTargets = CollectBranchTargets(method);

            if (rewritesByMethod.TryGetValue(method, out List<ArrayAddressRewrite>? rewrites))
            {
                foreach (ArrayAddressRewrite rewrite in rewrites)
                {
                    ApplyArrayAddressRewrite(rewrite);
                }
            }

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
                            ArrayAccess.Length => woven.Length,
                            _ => throw new WeaverException(
                                $"an array address rewrite for '{woven.Field.FullName}' was not reserved"),
                        };
                        fusions.Add((instruction, consumer, target));
                    }
                }
                else if (instruction.OpCode == OpCodes.Stfld)
                {
                    if (isConstructor && method.DeclaringType == woven.Field.DeclaringType &&
                        IsThisFieldReceiver(method, instruction))
                    {
                        if (!woven.PreserveConstructorScratch)
                        {
                            ctorDrops.Add(instruction);
                        }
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
                "across control flow. Read or assign individual elements, use a bounded value-element " +
                "read/modify/write, read the array's Length, or replace the whole array (arr = new T[n]). " +
                "Sites:\n" +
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

                if (cur.OpCode == OpCodes.Ldelema && depth == guardDepth + 1)
                {
                    return (cur, ArrayAccess.Address);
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
        var compoundFields = listPlan.ToDictionary(
            pair => pair.Key,
            pair => new CompoundCollectionField(
                pair.Value.ShimGetter,
                new[] { pair.Value.ElementType }));

        foreach (MethodDefinition method in methods)
        {
            bool isConstructor = method.IsConstructor && !method.IsStatic;
            ILProcessor il = method.Body.GetILProcessor();

            CompoundCollectionRewrite compound = PlanCompoundCollectionIndexers(
                module,
                method,
                compoundFields,
                ListOpenTypeFullName,
                api.AcaciaScriptListDef);
            ApplyCompoundCollectionRewrite(compound);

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
                    if (isConstructor && method.DeclaringType == woven.Field.DeclaringType &&
                        IsThisFieldReceiver(method, instruction))
                    {
                        if (!woven.PreserveConstructorScratch)
                        {
                            ctorDrops.Add(instruction);
                        }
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

                if (declaring is not null && api.ShimInterfaceClosure.Contains(declaring.FullName))
                {
                    // A call through an interface the view implements.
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
        if (!AllEnumeratorStoresAreCompatible(
            method, local, getEnumerator, woven.ShimGetter, null))
        {
            return ListConsumer.Diag(
                "the list enumerator local has mixed or non-woven collection producers");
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

    /// <summary>
    /// The view member matching a concrete collection member by generic signature
    /// shape. Name/arity alone is not sufficient for overloads such as
    /// <c>Remove(TKey)</c> and <c>Remove(TKey, out TValue)</c>.
    /// </summary>
    private static MethodDefinition? FindShimMember(WeaveApi api, MethodReference called)
        => FindShimMember(api.AcaciaScriptListDef, called);

    private static MethodDefinition? FindShimMember(TypeDefinition shimType, MethodReference called)
        => shimType.Methods.FirstOrDefault(candidate =>
            !candidate.IsStatic &&
            candidate.Name == called.Name &&
            candidate.GenericParameters.Count == called.GenericParameters.Count &&
            candidate.Parameters.Count == called.Parameters.Count &&
            candidate.Parameters.Select(p => SignatureShape(p.ParameterType, candidate.DeclaringType))
                .SequenceEqual(
                    called.Parameters.Select(p => SignatureShape(p.ParameterType, called.DeclaringType)),
                    System.StringComparer.Ordinal));

    /// <summary>
    /// One concrete collection field whose compiler-generated compound-indexer
    /// temporaries may be retyped to the field's live view.
    /// </summary>
    private sealed record CompoundCollectionField(
        MethodDefinition ShimGetter,
        TypeReference[] TypeArguments);

    private sealed record CompoundCollectionLocal(
        VariableDefinition Local,
        GenericInstanceType TargetType);

    private sealed class CompoundCollectionRewrite
    {
        public List<(Instruction Load, MethodDefinition ShimGetter)> FieldLoads { get; } = new();
        public List<(Instruction Call, MethodReference Target)> Redirects { get; } = new();
        public List<CompoundCollectionLocal> Locals { get; } = new();
    }

    /// <summary>
    /// Plan the two straight-line shapes Roslyn emits for a concrete collection
    /// compound indexer. Statement/checked compounds spill the concrete collection
    /// to a local and load it once for the getter and once for the setter. Prefix and
    /// postfix increments keep the receiver on the stack with <c>dup</c>. Only those
    /// proven shapes are lifted onto the live view; an authored concrete local with
    /// a mixed producer or any other use remains a loud concrete-sink diagnostic in
    /// the ordinary collection rewrite.
    /// </summary>
    private static CompoundCollectionRewrite PlanCompoundCollectionIndexers(
        ModuleDefinition module,
        MethodDefinition method,
        Dictionary<FieldDefinition, CompoundCollectionField> fields,
        string sourceCollectionFullName,
        TypeDefinition targetCollection)
    {
        var rewrite = new CompoundCollectionRewrite();
        var plannedLoads = new HashSet<Instruction>();
        var plannedCalls = new HashSet<Instruction>();
        HashSet<Instruction> branchTargets = CollectBranchTargets(method);

        foreach (VariableDefinition local in method.Body.Variables)
        {
            if (local.VariableType is not GenericInstanceType localType ||
                SafeResolve(localType)?.FullName != sourceCollectionFullName)
            {
                continue;
            }

            var stores = method.Body.Instructions
                .Where(instruction => ReferenceEquals(StoreLocal(method, instruction), local))
                .ToList();
            if (stores.Count == 0)
            {
                continue;
            }

            var producers = new List<(Instruction Load, CompoundCollectionField Field)>();
            bool hasWovenProducer = false;
            bool compatible = true;
            foreach (Instruction store in stores)
            {
                Instruction? producer = PreviousNonNop(store);
                if (producer?.OpCode == OpCodes.Ldfld &&
                    producer.Operand is FieldReference fieldReference)
                {
                    FieldDefinition? field = fieldReference.Resolve();
                    if (field is not null && fields.TryGetValue(field, out CompoundCollectionField? woven))
                    {
                        hasWovenProducer = true;
                        if (branchTargets.Contains(store) || branchTargets.Contains(producer) ||
                            !SameTypeArguments(localType.GenericArguments, woven.TypeArguments) ||
                            woven.ShimGetter.ReturnType.FullName !=
                                MakeClosedType(module, targetCollection, woven.TypeArguments).FullName)
                        {
                            compatible = false;
                            break;
                        }
                        producers.Add((producer, woven));
                        continue;
                    }
                }

                compatible = false;
                break;
            }

            if (!hasWovenProducer || !compatible ||
                method.Body.Instructions.Any(instruction => LoadsLocalAddress(instruction, local)))
            {
                continue;
            }

            CompoundCollectionField first = producers[0].Field;
            var redirects = new List<(Instruction Call, MethodReference Target)>();
            bool sawGetter = false;
            bool sawSetter = false;
            foreach (Instruction load in method.Body.Instructions
                .Where(instruction => LoadsLocalValue(method, instruction, local)))
            {
                if (!TryPlanConcreteIndexerConsumer(
                    module,
                    method,
                    load,
                    sourceCollectionFullName,
                    targetCollection,
                    first.TypeArguments,
                    branchTargets,
                    out Instruction? call,
                    out MethodReference? target,
                    out bool isGetter))
                {
                    compatible = false;
                    break;
                }

                redirects.Add((call!, target!));
                sawGetter |= isGetter;
                sawSetter |= !isGetter;
            }

            if (!compatible || !sawGetter || !sawSetter)
            {
                continue;
            }

            rewrite.Locals.Add(new CompoundCollectionLocal(
                local,
                MakeClosedType(module, targetCollection, first.TypeArguments)));
            foreach ((Instruction load, CompoundCollectionField field) in producers)
            {
                if (plannedLoads.Add(load))
                {
                    rewrite.FieldLoads.Add((load, field.ShimGetter));
                }
            }
            foreach ((Instruction call, MethodReference target) in redirects)
            {
                if (plannedCalls.Add(call))
                {
                    rewrite.Redirects.Add((call, target));
                }
            }
        }

        foreach (Instruction instruction in method.Body.Instructions.ToArray())
        {
            if (plannedLoads.Contains(instruction) || instruction.OpCode != OpCodes.Ldfld ||
                instruction.Operand is not FieldReference fieldReference)
            {
                continue;
            }

            FieldDefinition? field = fieldReference.Resolve();
            if (field is null || !fields.TryGetValue(field, out CompoundCollectionField? woven) ||
                !TryPlanDuplicatedIndexerPair(
                    module,
                    method,
                    instruction,
                    sourceCollectionFullName,
                    targetCollection,
                    woven.TypeArguments,
                    branchTargets,
                    out Instruction? getter,
                    out MethodReference? getterTarget,
                    out Instruction? setter,
                    out MethodReference? setterTarget))
            {
                continue;
            }

            plannedLoads.Add(instruction);
            rewrite.FieldLoads.Add((instruction, woven.ShimGetter));
            if (plannedCalls.Add(getter!))
            {
                rewrite.Redirects.Add((getter!, getterTarget!));
            }
            if (plannedCalls.Add(setter!))
            {
                rewrite.Redirects.Add((setter!, setterTarget!));
            }
        }

        return rewrite;
    }

    private static bool TryPlanConcreteIndexerConsumer(
        ModuleDefinition module,
        MethodDefinition method,
        Instruction producer,
        string sourceCollectionFullName,
        TypeDefinition targetCollection,
        TypeReference[] typeArguments,
        HashSet<Instruction> branchTargets,
        out Instruction? call,
        out MethodReference? target,
        out bool isGetter)
    {
        call = null;
        target = null;
        isGetter = false;
        (Instruction? consumer, int depth, int pops, string? diagnostic) =
            FindCollectionConsumer(producer);
        if (consumer is null || diagnostic is not null ||
            !IsStraightLineRange(producer, consumer, branchTargets) ||
            consumer.Operand is not MethodReference called ||
            (consumer.OpCode != OpCodes.Call && consumer.OpCode != OpCodes.Callvirt) ||
            !called.HasThis || pops - depth != 0 ||
            SafeResolve(called.DeclaringType)?.FullName != sourceCollectionFullName ||
            !IsIndexerGetOrSet(called, out isGetter))
        {
            return false;
        }

        MethodDefinition? member = FindShimMember(targetCollection, called);
        if (member is null)
        {
            return false;
        }

        call = consumer;
        target = MakeMemberRef(module, member, typeArguments);
        return true;
    }

    private static bool TryPlanDuplicatedIndexerPair(
        ModuleDefinition module,
        MethodDefinition method,
        Instruction load,
        string sourceCollectionFullName,
        TypeDefinition targetCollection,
        TypeReference[] typeArguments,
        HashSet<Instruction> branchTargets,
        out Instruction? getter,
        out MethodReference? getterTarget,
        out Instruction? setter,
        out MethodReference? setterTarget)
    {
        getter = null;
        getterTarget = null;
        setter = null;
        setterTarget = null;

        int depth = 1;
        Instruction? duplicate = null;
        Instruction? pairedGetter = null;
        Instruction? terminal = null;
        MethodReference? terminalCall = null;
        for (Instruction? current = load.Next; current is not null; current = current.Next)
        {
            if (branchTargets.Contains(current) || IsFlowBreak(current.OpCode))
            {
                return false;
            }

            (int pops, int pushes) = StackDelta(current);
            if (pops == PopAllSentinel || depth - pops < 0)
            {
                return false;
            }

            if (current.OpCode == OpCodes.Dup)
            {
                if (duplicate is not null || depth != 1)
                {
                    return false;
                }
                duplicate = current;
            }
            else if ((current.OpCode == OpCodes.Call || current.OpCode == OpCodes.Callvirt) &&
                     current.Operand is MethodReference called &&
                     SafeResolve(called.DeclaringType)?.FullName == sourceCollectionFullName)
            {
                if (called.HasThis && called.Name == "set_Item" &&
                    called.Parameters.Count == 2 && depth + pushes - pops == 0)
                {
                    terminal = current;
                    terminalCall = called;
                    break;
                }

                if (!called.HasThis || pairedGetter is not null || duplicate is null ||
                    called.Name != "get_Item" || called.Parameters.Count != 1 ||
                    depth - pops != 1 || !OnlyIndexerArgumentsBetween(duplicate, current, called))
                {
                    return false;
                }
                pairedGetter = current;
            }

            if (current.OpCode != OpCodes.Dup && depth - pops < 1)
            {
                return false;
            }

            depth += pushes - pops;
            if (depth == 0)
            {
                return false;
            }
        }

        if (terminal is null || terminalCall is null ||
            pairedGetter?.Operand is not MethodReference getterCall ||
            !IsStraightLineRange(load, terminal, branchTargets))
        {
            return false;
        }
        MethodDefinition? getterMember = FindShimMember(targetCollection, getterCall);
        MethodDefinition? setterMember = FindShimMember(targetCollection, terminalCall);
        if (getterMember is null || setterMember is null)
        {
            return false;
        }

        getter = pairedGetter;
        getterTarget = MakeMemberRef(module, getterMember, typeArguments);
        setter = terminal;
        setterTarget = MakeMemberRef(module, setterMember, typeArguments);
        return true;
    }

    private static bool OnlyIndexerArgumentsBetween(
        Instruction duplicate,
        Instruction call,
        MethodReference called)
    {
        int pushes = 0;
        for (Instruction? current = duplicate.Next; current is not null && current != call; current = current.Next)
        {
            (int pops, int produced) = StackDelta(current);
            if (pops != 0 || produced == 0 || IsFlowBreak(current.OpCode))
            {
                return false;
            }
            pushes += produced;
        }
        return pushes == called.Parameters.Count;
    }

    private static bool IsStraightLineRange(
        Instruction producer,
        Instruction consumer,
        HashSet<Instruction> branchTargets)
    {
        for (Instruction? current = producer.Next; current is not null; current = current.Next)
        {
            if (branchTargets.Contains(current) ||
                (current != consumer && IsFlowBreak(current.OpCode)))
            {
                return false;
            }
            if (current == consumer)
            {
                return true;
            }
        }
        return false;
    }

    private static bool IsIndexerGetOrSet(MethodReference method, out bool isGetter)
    {
        isGetter = method.Name == "get_Item" && method.Parameters.Count == 1;
        return isGetter || method.Name == "set_Item" && method.Parameters.Count == 2;
    }

    private static bool SameTypeArguments(
        IList<TypeReference> left,
        IReadOnlyList<TypeReference> right)
    {
        if (left.Count != right.Count)
        {
            return false;
        }
        for (int i = 0; i < left.Count; i++)
        {
            if (left[i].FullName != right[i].FullName)
            {
                return false;
            }
        }
        return true;
    }

    private static void ApplyCompoundCollectionRewrite(CompoundCollectionRewrite rewrite)
    {
        foreach (CompoundCollectionLocal local in rewrite.Locals)
        {
            local.Local.VariableType = local.TargetType;
        }
        foreach ((Instruction load, MethodDefinition shimGetter) in rewrite.FieldLoads)
        {
            load.OpCode = OpCodes.Call;
            load.Operand = shimGetter;
        }
        foreach ((Instruction call, MethodReference target) in rewrite.Redirects)
        {
            call.Operand = target;
        }
    }

    private static string SignatureShape(TypeReference type, TypeReference declaringType)
    {
        if (type is GenericParameter generic)
        {
            return generic.Type == GenericParameterType.Method
                ? $"M{generic.Position}"
                : $"T{generic.Position}";
        }

        return type switch
        {
            ByReferenceType byReference => "&" + SignatureShape(byReference.ElementType, declaringType),
            PointerType pointer => "*" + SignatureShape(pointer.ElementType, declaringType),
            ArrayType array => $"[{array.Rank}]" + SignatureShape(array.ElementType, declaringType),
            GenericInstanceType instance =>
                instance.ElementType.FullName + "<" +
                string.Join(",", instance.GenericArguments.Select(a => SignatureShape(a, declaringType))) + ">",
            _ => type.FullName,
        };
    }

    /// <summary>
    /// True when the live view is assignable to <paramref name="target"/> through
    /// an interface the view implements. Concrete <c>List&lt;T&gt;</c> and
    /// <see cref="object"/> targets are rejected because they require concrete/null
    /// identity semantics the live view cannot preserve.
    /// </summary>
    private static bool IsShimAssignable(WeaveApi api, TypeReference target)
    {
        TypeDefinition? resolved = target.Resolve();
        if (resolved is null)
        {
            return false;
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

    private static bool LoadsLocalValue(
        MethodDefinition method, Instruction instruction, VariableDefinition local)
        => instruction.OpCode.Code switch
        {
            Code.Ldloc_0 => ReferenceEquals(VariableAt(method, 0), local),
            Code.Ldloc_1 => ReferenceEquals(VariableAt(method, 1), local),
            Code.Ldloc_2 => ReferenceEquals(VariableAt(method, 2), local),
            Code.Ldloc_3 => ReferenceEquals(VariableAt(method, 3), local),
            Code.Ldloc or Code.Ldloc_S => ReferenceEquals(instruction.Operand, local),
            _ => false,
        };

    private static bool LoadsLocalAddress(Instruction instruction, VariableDefinition local)
        => (instruction.OpCode.Code is Code.Ldloca or Code.Ldloca_S) &&
           ReferenceEquals(instruction.Operand, local);

    private static string ListDiag(WovenListField woven, MethodDefinition method, Instruction at, string reason)
        => $"  {woven.DeclaringType.FullName}.{woven.Field.Name} (List): {reason} in " +
           $"{method.FullName} at IL_{at.Offset:x4}";

    private sealed class LiveCollectionUse
    {
        public List<(Instruction Instruction, MethodReference Target)> Redirects { get; } = new();
        public List<EnumeratorRetype> Enumerators { get; } = new();
        public List<ViewLocalRetype> ViewLocals { get; } = new();
        public string? Diagnostic { get; set; }
    }

    private sealed record EnumeratorRetype(
        VariableDefinition Local,
        string SourceEnumeratorFullName,
        TypeDefinition TargetEnumerator,
        TypeReference[] TypeArguments);

    private sealed record ViewLocalRetype(
        VariableDefinition Local,
        TypeDefinition TargetView,
        TypeReference[] TypeArguments);

    private enum DictionaryProjection
    {
        Keys,
        Values,
    }

    private static void RewriteDictionaryFieldAccess(
        ModuleDefinition module,
        WeaveApi api,
        List<MethodDefinition> methods,
        Dictionary<FieldDefinition, WovenDictionaryField> dictionaryPlan)
    {
        if (dictionaryPlan.Count == 0)
        {
            return;
        }

        var diagnostics = new List<string>();
        var compoundFields = dictionaryPlan.ToDictionary(
            pair => pair.Key,
            pair => new CompoundCollectionField(
                pair.Value.ShimGetter,
                new[] { pair.Value.KeyType, pair.Value.ValueType }));
        foreach (MethodDefinition method in methods)
        {
            bool isConstructor = method.IsConstructor && !method.IsStatic;
            ILProcessor il = method.Body.GetILProcessor();
            CompoundCollectionRewrite compound = PlanCompoundCollectionIndexers(
                module,
                method,
                compoundFields,
                DictionaryOpenTypeFullName,
                api.AcaciaScriptDictionaryDef);
            ApplyCompoundCollectionRewrite(compound);
            var loads = new List<(Instruction Load, WovenDictionaryField Woven, LiveCollectionUse Use)>();
            var stores = new List<(Instruction Store, WovenDictionaryField Woven, bool Drop)>();

            foreach (Instruction instruction in method.Body.Instructions.ToArray())
            {
                if (instruction.Operand is not FieldReference fieldReference)
                {
                    continue;
                }

                FieldDefinition? field = fieldReference.Resolve();
                if (field is null || !dictionaryPlan.TryGetValue(field, out WovenDictionaryField? woven))
                {
                    continue;
                }

                if (instruction.OpCode == OpCodes.Ldfld)
                {
                    LiveCollectionUse use = AnalyzeDictionaryLoad(module, api, method, instruction, woven);
                    if (use.Diagnostic is not null)
                    {
                        diagnostics.Add(DictionaryDiag(woven, method, instruction, use.Diagnostic));
                    }
                    else
                    {
                        loads.Add((instruction, woven, use));
                    }
                }
                else if (instruction.OpCode == OpCodes.Stfld)
                {
                    if (AssignedByDirectUnsupportedComparerConstruction(
                        instruction, DictionaryOpenTypeFullName))
                    {
                        diagnostics.Add(DictionaryDiag(
                            woven,
                            method,
                            instruction,
                            "an assigned Dictionary<TKey,TValue> is constructed with a custom comparer"));
                        continue;
                    }

                    bool constructorScratch =
                        isConstructor && method.DeclaringType == woven.Field.DeclaringType &&
                        IsThisFieldReceiver(method, instruction);
                    if (!constructorScratch || !woven.PreserveConstructorScratch)
                    {
                        stores.Add((instruction, woven, constructorScratch));
                    }
                }
                else if (instruction.OpCode == OpCodes.Ldflda)
                {
                    diagnostics.Add(DictionaryDiag(
                        woven, method, instruction, "the dictionary field is taken by managed address (ldflda)"));
                }
            }

            foreach ((Instruction load, WovenDictionaryField woven, LiveCollectionUse use) in loads)
            {
                load.OpCode = OpCodes.Call;
                load.Operand = woven.ShimGetter;
                foreach ((Instruction consumer, MethodReference target) in use.Redirects)
                {
                    consumer.Operand = target;
                }
                foreach (ViewLocalRetype viewLocal in use.ViewLocals)
                {
                    viewLocal.Local.VariableType = MakeClosedType(
                        module, viewLocal.TargetView, viewLocal.TypeArguments);
                }
                foreach (EnumeratorRetype enumerator in use.Enumerators)
                {
                    RedirectCollectionEnumerator(module, method, enumerator);
                }
            }

            foreach ((Instruction store, WovenDictionaryField woven, bool drop) in stores)
            {
                if (drop)
                {
                    store.OpCode = OpCodes.Pop;
                    store.Operand = null;
                    il.InsertAfter(store, il.Create(OpCodes.Pop));
                }
                else
                {
                    store.OpCode = OpCodes.Call;
                    store.Operand = woven.SetAll;
                }
            }
        }

        if (diagnostics.Count > 0)
        {
            throw new WeaverException(
                "a woven serialized Dictionary<TKey,TValue> field is used in a shape the live-view rewrite " +
                "cannot weave. Supported dictionary members, foreach, Keys/Values traversal, whole-field " +
                "assignment, and interface/LINQ uses remain live. Custom comparers, CollectionsMarshal ref " +
                "access, concrete Dictionary/KeyCollection/ValueCollection sinks, and unsupported concrete " +
                "members are not supported. Sites:\n" + string.Join("\n", diagnostics));
        }
    }

    private static LiveCollectionUse AnalyzeDictionaryLoad(
        ModuleDefinition module,
        WeaveApi api,
        MethodDefinition method,
        Instruction load,
        WovenDictionaryField woven)
    {
        (Instruction? consumer, int depth, int pops, string? diagnostic) = FindCollectionConsumer(load);
        if (consumer is null)
        {
            return new LiveCollectionUse { Diagnostic = diagnostic };
        }

        var use = new LiveCollectionUse();
        if (consumer.OpCode == OpCodes.Call || consumer.OpCode == OpCodes.Callvirt ||
            consumer.OpCode == OpCodes.Newobj)
        {
            if (consumer.Operand is not MethodReference called)
            {
                use.Diagnostic = "the dictionary is consumed by a call with no method operand";
                return use;
            }

            bool isInstance = called.HasThis && consumer.OpCode != OpCodes.Newobj;
            int indexFromBottom = pops - depth;
            if (isInstance && indexFromBottom == 0)
            {
                TypeDefinition? declaring = SafeResolve(called.DeclaringType);
                if (declaring?.FullName == DictionaryOpenTypeFullName)
                {
                    if (called.Name == "GetEnumerator" && called.Parameters.Count == 0)
                    {
                        AddForeachRewrite(
                            module,
                            method,
                            consumer,
                            DictionaryEnumeratorFullName,
                            api.DictionaryGetEnumerator,
                            api.AcaciaScriptDictionaryEnumeratorDef,
                            woven.ShimGetter,
                            null,
                            new[] { woven.KeyType, woven.ValueType },
                            use,
                            "dictionary");
                        return use;
                    }

                    if ((called.Name == "get_Keys" || called.Name == "get_Values") &&
                        called.Parameters.Count == 0)
                    {
                        DictionaryProjection projection = called.Name == "get_Keys"
                            ? DictionaryProjection.Keys
                            : DictionaryProjection.Values;
                        MethodDefinition? target = FindShimMember(api.AcaciaScriptDictionaryDef, called);
                        if (target is null)
                        {
                            use.Diagnostic = $"the Dictionary<TKey,TValue> member '{called.Name}' has no live-view equivalent";
                            return use;
                        }
                        use.Redirects.Add((
                            consumer,
                            MakeMemberRef(module, target, woven.KeyType, woven.ValueType)));
                        AnalyzeDictionaryProjection(
                            module, api, method, consumer, woven, projection, use);
                        return use;
                    }

                    MethodDefinition? member = FindShimMember(api.AcaciaScriptDictionaryDef, called);
                    if (member is null)
                    {
                        use.Diagnostic =
                            $"the Dictionary<TKey,TValue> member '{called.Name}' with signature " +
                            $"'{called.FullName}' has no live-view equivalent";
                        return use;
                    }
                    use.Redirects.Add((
                        consumer,
                        MakeMemberRef(module, member, woven.KeyType, woven.ValueType)));
                    return use;
                }

                if (declaring is not null &&
                    api.DictionaryShimInterfaceClosure.Contains(declaring.FullName))
                {
                    return use;
                }

                use.Diagnostic =
                    $"the dictionary is the receiver of '{called.DeclaringType?.FullName}::{called.Name}', " +
                    "which the live view does not implement";
                return use;
            }

            int parameterIndex = indexFromBottom - (isInstance ? 1 : 0);
            if (called.DeclaringType.FullName == CollectionsMarshalFullName)
            {
                use.Diagnostic =
                    $"CollectionsMarshal::{called.Name} requests a managed ref into Dictionary storage";
                return use;
            }
            if (parameterIndex < 0 || parameterIndex >= called.Parameters.Count)
            {
                use.Diagnostic = "the dictionary argument position could not be resolved";
                return use;
            }

            if (!IsLiveViewAssignable(
                called.Parameters[parameterIndex].ParameterType,
                DictionaryOpenTypeFullName,
                api.DictionaryShimInterfaceClosure))
            {
                use.Diagnostic =
                    $"the dictionary is passed to '{called.DeclaringType?.FullName}::{called.Name}' as a " +
                    "concrete Dictionary<TKey,TValue> parameter";
            }
            return use;
        }

        TypeReference? sink = SinkTargetType(method, consumer);
        if (sink is null || !IsLiveViewAssignable(
            sink, DictionaryOpenTypeFullName, api.DictionaryShimInterfaceClosure))
        {
            use.Diagnostic = sink is null
                ? "the dictionary escapes to an operation the live view cannot satisfy"
                : "the dictionary is stored into a concrete Dictionary<TKey,TValue> slot";
        }
        return use;
    }

    private static void AnalyzeDictionaryProjection(
        ModuleDefinition module,
        WeaveApi api,
        MethodDefinition method,
        Instruction projectionCall,
        WovenDictionaryField woven,
        DictionaryProjection projection,
        LiveCollectionUse use)
    {
        (Instruction? consumer, int depth, int pops, string? diagnostic) =
            FindCollectionConsumer(projectionCall);
        if (consumer is null)
        {
            use.Diagnostic = diagnostic;
            return;
        }

        TypeDefinition targetView;
        TypeDefinition targetEnumerator;
        MethodDefinition targetGetEnumerator;
        HashSet<string> interfaceClosure;
        string sourceViewName;
        string sourceEnumeratorName;
        string label;
        if (projection == DictionaryProjection.Keys)
        {
            sourceViewName = DictionaryKeyCollectionFullName;
            sourceEnumeratorName = DictionaryKeyEnumeratorFullName;
            targetView = api.AcaciaScriptDictionaryKeyCollectionDef;
            targetEnumerator = api.AcaciaScriptDictionaryKeyEnumeratorDef;
            targetGetEnumerator = api.DictionaryKeyGetEnumerator;
            interfaceClosure = api.DictionaryKeyInterfaceClosure;
            label = "Keys";
        }
        else
        {
            sourceViewName = DictionaryValueCollectionFullName;
            sourceEnumeratorName = DictionaryValueEnumeratorFullName;
            targetView = api.AcaciaScriptDictionaryValueCollectionDef;
            targetEnumerator = api.AcaciaScriptDictionaryValueEnumeratorDef;
            targetGetEnumerator = api.DictionaryValueGetEnumerator;
            interfaceClosure = api.DictionaryValueInterfaceClosure;
            label = "Values";
        }
        if (consumer.OpCode == OpCodes.Call || consumer.OpCode == OpCodes.Callvirt ||
            consumer.OpCode == OpCodes.Newobj)
        {
            if (consumer.Operand is not MethodReference called)
            {
                use.Diagnostic = $"the dictionary {label} view is consumed by a call with no method operand";
                return;
            }

            bool isInstance = called.HasThis && consumer.OpCode != OpCodes.Newobj;
            int indexFromBottom = pops - depth;
            if (isInstance && indexFromBottom == 0)
            {
                TypeDefinition? declaring = SafeResolve(called.DeclaringType);
                if (declaring?.FullName == sourceViewName)
                {
                    if (called.Name == "GetEnumerator" && called.Parameters.Count == 0)
                    {
                        AddForeachRewrite(
                            module,
                            method,
                            consumer,
                            sourceEnumeratorName,
                            targetGetEnumerator,
                            targetEnumerator,
                            woven.ShimGetter,
                            projection == DictionaryProjection.Keys ? "get_Keys" : "get_Values",
                            new[] { woven.KeyType, woven.ValueType },
                            use,
                            $"dictionary {label}");
                        return;
                    }

                    MethodDefinition? member = FindShimMember(targetView, called);
                    if (member is null)
                    {
                        use.Diagnostic =
                            $"the Dictionary<TKey,TValue>.{label} member '{called.Name}' with signature " +
                            $"'{called.FullName}' has no live-view equivalent";
                        return;
                    }
                    use.Redirects.Add((
                        consumer,
                        MakeMemberRef(module, member, woven.KeyType, woven.ValueType)));
                    return;
                }

                if (declaring is not null && interfaceClosure.Contains(declaring.FullName))
                {
                    return;
                }

                use.Diagnostic =
                    $"the dictionary {label} view is the receiver of " +
                    $"'{called.DeclaringType?.FullName}::{called.Name}', which the live view does not implement";
                return;
            }

            int parameterIndex = indexFromBottom - (isInstance ? 1 : 0);
            if (parameterIndex < 0 || parameterIndex >= called.Parameters.Count)
            {
                use.Diagnostic = $"the dictionary {label} argument position could not be resolved";
                return;
            }
            if (!IsLiveViewAssignable(
                called.Parameters[parameterIndex].ParameterType, sourceViewName, interfaceClosure))
            {
                use.Diagnostic =
                    $"the dictionary {label} view is passed to " +
                    $"'{called.DeclaringType?.FullName}::{called.Name}' as a concrete {label} collection";
            }
            return;
        }

        TypeReference? sink = SinkTargetType(method, consumer);
        VariableDefinition? local = StoreLocal(method, consumer);
        if (local is not null && SafeResolve(local.VariableType)?.FullName == sourceViewName)
        {
            if (!use.ViewLocals.Any(item => ReferenceEquals(item.Local, local)))
            {
                string projectionMethodName = projection == DictionaryProjection.Keys
                    ? "get_Keys"
                    : "get_Values";
                if (!AllProjectionViewStoresAreCompatible(
                    method, local, projectionMethodName, woven.ShimGetter))
                {
                    use.Diagnostic =
                        $"the dictionary {label} local has mixed or non-woven projection producers";
                    return;
                }
                use.ViewLocals.Add(new ViewLocalRetype(
                    local, targetView, new[] { woven.KeyType, woven.ValueType }));
                for (Instruction? current = consumer.Next; current is not null; current = current.Next)
                {
                    if (!LoadsLocalValue(method, current, local))
                    {
                        continue;
                    }
                    AnalyzeDictionaryProjection(
                        module, api, method, current, woven, projection, use);
                    if (use.Diagnostic is not null)
                    {
                        return;
                    }
                }
            }
            return;
        }
        if (sink is null || !IsLiveViewAssignable(sink, sourceViewName, interfaceClosure))
        {
            use.Diagnostic = sink is null
                ? $"the dictionary {label} view escapes to an operation the live view cannot satisfy"
                : $"the dictionary {label} view is stored into a concrete {label} collection slot";
        }
    }

    private static (Instruction? Consumer, int Depth, int Pops, string? Diagnostic)
        FindCollectionConsumer(Instruction producer)
    {
        const int guardDepth = 1;
        int depth = guardDepth;
        var visited = new HashSet<Instruction>();
        for (Instruction? current = producer.Next; current is not null;)
        {
            if (!visited.Add(current))
            {
                return (null, 0, 0, "the collection reference flows through a cycle before it is consumed");
            }
            if (current.OpCode.Code is Code.Leave or Code.Leave_S)
            {
                return (null, 0, 0, "the collection reference is live across a protected-region exit (leave)");
            }

            (int pops, int pushes) = StackDelta(current);
            if (pops == PopAllSentinel)
            {
                return (null, 0, 0, "the collection reference is cleared by a stack-emptying instruction");
            }
            if (depth - pops < guardDepth)
            {
                return (current, depth, pops, null);
            }
            depth += pushes - pops;

            if (current.OpCode.FlowControl == FlowControl.Branch)
            {
                current = current.Operand as Instruction;
                continue;
            }
            if (current.OpCode.FlowControl is FlowControl.Return or FlowControl.Throw)
            {
                return (null, 0, 0, "the collection reference reaches a return or throw without being consumed");
            }
            current = current.Next;
        }
        return (null, 0, 0, "the collection reference is never consumed");
    }

    private static void AddForeachRewrite(
        ModuleDefinition module,
        MethodDefinition method,
        Instruction getEnumerator,
        string sourceEnumeratorFullName,
        MethodDefinition targetGetEnumerator,
        TypeDefinition targetEnumerator,
        MethodDefinition shimGetter,
        string? projectionMethodName,
        TypeReference[] typeArguments,
        LiveCollectionUse use,
        string label)
    {
        Instruction? store = getEnumerator.Next;
        while (store is not null && store.OpCode == OpCodes.Nop)
        {
            store = store.Next;
        }
        VariableDefinition? local = store is null ? null : StoreLocal(method, store);
        if (local is null || SafeResolve(local.VariableType)?.FullName != sourceEnumeratorFullName)
        {
            use.Diagnostic = $"a foreach over the {label} does not use its expected struct enumerator local";
            return;
        }
        if (!AllEnumeratorStoresAreCompatible(
            method, local, getEnumerator, shimGetter, projectionMethodName))
        {
            use.Diagnostic =
                $"the {label} enumerator local has mixed or non-woven collection producers";
            return;
        }

        use.Redirects.Add((getEnumerator, MakeMemberRef(module, targetGetEnumerator, typeArguments)));
        use.Enumerators.Add(new EnumeratorRetype(
            local, sourceEnumeratorFullName, targetEnumerator, typeArguments));
    }

    private static bool AllEnumeratorStoresAreCompatible(
        MethodDefinition method,
        VariableDefinition local,
        Instruction initialGetEnumerator,
        MethodDefinition shimGetter,
        string? projectionMethodName)
    {
        if (initialGetEnumerator.Operand is not MethodReference initialCall)
        {
            return false;
        }
        string? sourceCollection = SafeResolve(initialCall.DeclaringType)?.FullName;
        if (sourceCollection is null)
        {
            return false;
        }

        HashSet<Instruction> branchTargets = CollectBranchTargets(method);
        bool found = false;
        foreach (Instruction instruction in method.Body.Instructions)
        {
            if (!ReferenceEquals(StoreLocal(method, instruction), local))
            {
                continue;
            }
            found = true;
            if (branchTargets.Contains(instruction))
            {
                return false;
            }
            Instruction? producer = PreviousNonNop(instruction);
            if (producer?.Operand is not MethodReference getEnumerator ||
                (producer.OpCode != OpCodes.Call && producer.OpCode != OpCodes.Callvirt) ||
                getEnumerator.Name != "GetEnumerator" ||
                getEnumerator.Parameters.Count != 0 ||
                SafeResolve(getEnumerator.DeclaringType)?.FullName != sourceCollection)
            {
                return false;
            }
            if (branchTargets.Contains(producer))
            {
                return false;
            }

            producer = PreviousNonNop(producer);
            if (projectionMethodName is not null)
            {
                if (producer?.Operand is not MethodReference projection ||
                    (producer.OpCode != OpCodes.Call && producer.OpCode != OpCodes.Callvirt) ||
                    projection.Name != projectionMethodName ||
                    projection.Parameters.Count != 0 ||
                    SafeResolve(projection.DeclaringType)?.FullName != DictionaryOpenTypeFullName)
                {
                    return false;
                }
                if (branchTargets.Contains(producer))
                {
                    return false;
                }
                producer = PreviousNonNop(producer);
            }

            if (producer is null || branchTargets.Contains(producer) ||
                !IsCompatibleWovenFieldLoad(producer, shimGetter))
            {
                return false;
            }
        }
        return found;
    }

    private static bool AllProjectionViewStoresAreCompatible(
        MethodDefinition method,
        VariableDefinition local,
        string projectionMethodName,
        MethodDefinition shimGetter)
    {
        HashSet<Instruction> branchTargets = CollectBranchTargets(method);
        bool found = false;
        foreach (Instruction instruction in method.Body.Instructions)
        {
            if (!ReferenceEquals(StoreLocal(method, instruction), local))
            {
                continue;
            }
            found = true;
            if (branchTargets.Contains(instruction))
            {
                return false;
            }
            Instruction? projectionInstruction = PreviousNonNop(instruction);
            if (projectionInstruction?.Operand is not MethodReference projection ||
                (projectionInstruction.OpCode != OpCodes.Call &&
                    projectionInstruction.OpCode != OpCodes.Callvirt) ||
                projection.Name != projectionMethodName ||
                projection.Parameters.Count != 0 ||
                SafeResolve(projection.DeclaringType)?.FullName != DictionaryOpenTypeFullName ||
                branchTargets.Contains(projectionInstruction))
            {
                return false;
            }
            Instruction? fieldLoad = PreviousNonNop(projectionInstruction);
            if (fieldLoad is null || branchTargets.Contains(fieldLoad) ||
                !IsCompatibleWovenFieldLoad(fieldLoad, shimGetter))
            {
                return false;
            }
        }
        return found;
    }

    private static bool IsCompatibleWovenFieldLoad(
        Instruction? instruction, MethodDefinition expectedShimGetter)
    {
        if (instruction?.OpCode != OpCodes.Ldfld ||
            instruction.Operand is not FieldReference reference)
        {
            return false;
        }
        FieldDefinition? field = reference.Resolve();
        if (field is null)
        {
            return false;
        }
        string expectedReturn = expectedShimGetter.ReturnType.FullName;
        string expectedPrefix = $"<{field.Name}>k__";
        return field.DeclaringType.Methods.Any(method =>
            method.Name.StartsWith(expectedPrefix, StringComparison.Ordinal) &&
            method.Name.EndsWith("Shim", StringComparison.Ordinal) &&
            method.ReturnType.FullName == expectedReturn);
    }

    private static Instruction? PreviousNonNop(Instruction instruction)
    {
        Instruction? previous = instruction.Previous;
        while (previous is not null && previous.OpCode == OpCodes.Nop)
        {
            previous = previous.Previous;
        }
        return previous;
    }

    private static void RedirectCollectionEnumerator(
        ModuleDefinition module, MethodDefinition method, EnumeratorRetype retype)
    {
        GenericInstanceType closed = MakeClosedType(
            module, retype.TargetEnumerator, retype.TypeArguments);
        retype.Local.VariableType = closed;

        foreach (Instruction instruction in method.Body.Instructions)
        {
            if ((instruction.OpCode == OpCodes.Call || instruction.OpCode == OpCodes.Callvirt) &&
                instruction.Operand is MethodReference called &&
                SafeResolve(called.DeclaringType)?.FullName == retype.SourceEnumeratorFullName &&
                instruction.Previous is Instruction receiver &&
                LoadsLocalAddress(receiver, retype.Local))
            {
                MethodDefinition? member = FindShimMember(retype.TargetEnumerator, called);
                if (member is null)
                {
                    throw new WeaverException(
                        $"the foreach enumerator member '{called.FullName}' has no matching live-view " +
                        $"equivalent in {method.FullName}.");
                }
                instruction.Operand = MakeMemberRef(module, member, retype.TypeArguments);
            }
            else if (instruction.OpCode == OpCodes.Constrained &&
                     instruction.Operand is TypeReference constrained &&
                     SafeResolve(constrained)?.FullName == retype.SourceEnumeratorFullName &&
                     instruction.Previous is Instruction address &&
                     LoadsLocalAddress(address, retype.Local))
            {
                instruction.Operand = closed;
            }
        }
    }

    private static TypeDefinition? SafeResolve(TypeReference? type)
    {
        try
        {
            return type?.Resolve();
        }
        catch (AssemblyResolutionException)
        {
            return null;
        }
    }

    private static bool IsLiveViewAssignable(
        TypeReference target, string concreteSourceFullName, HashSet<string> interfaceClosure)
    {
        TypeDefinition? resolved = SafeResolve(target);
        if (resolved?.FullName == concreteSourceFullName)
        {
            return false;
        }
        return resolved?.IsInterface == true && interfaceClosure.Contains(resolved.FullName);
    }

    private static string DictionaryDiag(
        WovenDictionaryField woven, MethodDefinition method, Instruction at, string reason)
        => $"  {woven.DeclaringType.FullName}.{woven.Field.Name} (Dictionary): {reason} in " +
           $"{method.FullName} at IL_{at.Offset:x4}";

    private static void RewriteSetFieldAccess(
        ModuleDefinition module,
        WeaveApi api,
        List<MethodDefinition> methods,
        Dictionary<FieldDefinition, WovenSetField> setPlan)
    {
        if (setPlan.Count == 0)
        {
            return;
        }

        var diagnostics = new List<string>();
        foreach (MethodDefinition method in methods)
        {
            bool isConstructor = method.IsConstructor && !method.IsStatic;
            ILProcessor il = method.Body.GetILProcessor();
            var loads = new List<(Instruction Load, WovenSetField Woven, LiveCollectionUse Use)>();
            var stores = new List<(Instruction Store, WovenSetField Woven, bool Drop)>();

            foreach (Instruction instruction in method.Body.Instructions.ToArray())
            {
                if (instruction.Operand is not FieldReference fieldReference)
                {
                    continue;
                }

                FieldDefinition? field = fieldReference.Resolve();
                if (field is null || !setPlan.TryGetValue(field, out WovenSetField? woven))
                {
                    continue;
                }

                if (instruction.OpCode == OpCodes.Ldfld)
                {
                    LiveCollectionUse use = AnalyzeSetLoad(module, api, method, instruction, woven);
                    if (use.Diagnostic is not null)
                    {
                        diagnostics.Add(SetDiag(woven, method, instruction, use.Diagnostic));
                    }
                    else
                    {
                        loads.Add((instruction, woven, use));
                    }
                }
                else if (instruction.OpCode == OpCodes.Stfld)
                {
                    if (AssignedByDirectUnsupportedComparerConstruction(
                        instruction, HashSetOpenTypeFullName))
                    {
                        diagnostics.Add(SetDiag(
                            woven,
                            method,
                            instruction,
                            "an assigned HashSet<T> is constructed with a custom comparer"));
                        continue;
                    }

                    bool constructorScratch =
                        isConstructor && method.DeclaringType == woven.Field.DeclaringType &&
                        IsThisFieldReceiver(method, instruction);
                    if (!constructorScratch || !woven.PreserveConstructorScratch)
                    {
                        stores.Add((instruction, woven, constructorScratch));
                    }
                }
                else if (instruction.OpCode == OpCodes.Ldflda)
                {
                    diagnostics.Add(SetDiag(
                        woven, method, instruction, "the set field is taken by managed address (ldflda)"));
                }
            }

            foreach ((Instruction load, WovenSetField woven, LiveCollectionUse use) in loads)
            {
                load.OpCode = OpCodes.Call;
                load.Operand = woven.ShimGetter;
                foreach ((Instruction consumer, MethodReference target) in use.Redirects)
                {
                    consumer.Operand = target;
                }
                foreach (EnumeratorRetype enumerator in use.Enumerators)
                {
                    RedirectCollectionEnumerator(module, method, enumerator);
                }
            }

            foreach ((Instruction store, WovenSetField woven, bool drop) in stores)
            {
                if (drop)
                {
                    store.OpCode = OpCodes.Pop;
                    store.Operand = null;
                    il.InsertAfter(store, il.Create(OpCodes.Pop));
                }
                else
                {
                    store.OpCode = OpCodes.Call;
                    store.Operand = woven.SetAll;
                }
            }
        }

        if (diagnostics.Count > 0)
        {
            throw new WeaverException(
                "a woven serialized HashSet<T> field is used in a shape the live-view rewrite cannot weave. " +
                "Supported set members, foreach, whole-field assignment, and interface/LINQ uses remain " +
                "live. Custom comparers, concrete HashSet<T> sinks, and unsupported concrete members are " +
                "not supported. Sites:\n" + string.Join("\n", diagnostics));
        }
    }

    private static LiveCollectionUse AnalyzeSetLoad(
        ModuleDefinition module,
        WeaveApi api,
        MethodDefinition method,
        Instruction load,
        WovenSetField woven)
    {
        (Instruction? consumer, int depth, int pops, string? diagnostic) = FindCollectionConsumer(load);
        if (consumer is null)
        {
            return new LiveCollectionUse { Diagnostic = diagnostic };
        }

        var use = new LiveCollectionUse();
        if (consumer.OpCode == OpCodes.Call || consumer.OpCode == OpCodes.Callvirt ||
            consumer.OpCode == OpCodes.Newobj)
        {
            if (consumer.Operand is not MethodReference called)
            {
                use.Diagnostic = "the set is consumed by a call with no method operand";
                return use;
            }

            bool isInstance = called.HasThis && consumer.OpCode != OpCodes.Newobj;
            int indexFromBottom = pops - depth;
            if (isInstance && indexFromBottom == 0)
            {
                TypeDefinition? declaring = SafeResolve(called.DeclaringType);
                if (declaring?.FullName == HashSetOpenTypeFullName)
                {
                    if (called.Name == "GetEnumerator" && called.Parameters.Count == 0)
                    {
                        AddForeachRewrite(
                            module,
                            method,
                            consumer,
                            HashSetEnumeratorFullName,
                            api.HashSetGetEnumerator,
                            api.AcaciaScriptHashSetEnumeratorDef,
                            woven.ShimGetter,
                            null,
                            new[] { woven.ElementType },
                            use,
                            "set");
                        return use;
                    }

                    MethodDefinition? member = FindShimMember(api.AcaciaScriptHashSetDef, called);
                    if (member is null)
                    {
                        use.Diagnostic =
                            $"the HashSet<T> member '{called.Name}' with signature '{called.FullName}' " +
                            "has no live-view equivalent";
                        return use;
                    }
                    use.Redirects.Add((consumer, MakeMemberRef(module, member, woven.ElementType)));
                    return use;
                }

                if (declaring is not null &&
                    api.HashSetShimInterfaceClosure.Contains(declaring.FullName))
                {
                    return use;
                }

                use.Diagnostic =
                    $"the set is the receiver of '{called.DeclaringType?.FullName}::{called.Name}', " +
                    "which the live view does not implement";
                return use;
            }

            int parameterIndex = indexFromBottom - (isInstance ? 1 : 0);
            if (parameterIndex < 0 || parameterIndex >= called.Parameters.Count)
            {
                use.Diagnostic = "the set argument position could not be resolved";
                return use;
            }
            if (!IsLiveViewAssignable(
                called.Parameters[parameterIndex].ParameterType,
                HashSetOpenTypeFullName,
                api.HashSetShimInterfaceClosure))
            {
                use.Diagnostic =
                    $"the set is passed to '{called.DeclaringType?.FullName}::{called.Name}' as a concrete " +
                    "HashSet<T> parameter";
            }
            return use;
        }

        TypeReference? sink = SinkTargetType(method, consumer);
        if (sink is null || !IsLiveViewAssignable(
            sink, HashSetOpenTypeFullName, api.HashSetShimInterfaceClosure))
        {
            use.Diagnostic = sink is null
                ? "the set escapes to an operation the live view cannot satisfy"
                : "the set is stored into a concrete HashSet<T> slot";
        }
        return use;
    }

    private static bool AssignedByDirectUnsupportedComparerConstruction(
        Instruction store, string collectionFullName)
    {
        Instruction? producer = store.Previous;
        while (producer is not null && producer.OpCode == OpCodes.Nop)
        {
            producer = producer.Previous;
        }
        if (producer?.OpCode != OpCodes.Newobj || producer.Operand is not MethodReference ctor ||
            SafeResolve(ctor.DeclaringType)?.FullName != collectionFullName ||
            !ctor.Parameters.Any(parameter => IsEqualityComparerType(parameter.ParameterType)))
        {
            return false;
        }

        Instruction? comparerProducer = producer.Previous;
        while (comparerProducer is not null && comparerProducer.OpCode == OpCodes.Nop)
        {
            comparerProducer = comparerProducer.Previous;
        }
        return !IsAllowedComparerProducer(comparerProducer);
    }

    private static bool IsAllowedComparerProducer(Instruction? producer)
    {
        if (producer is null || producer.OpCode == OpCodes.Ldnull)
        {
            return true;
        }
        if ((producer.OpCode == OpCodes.Call || producer.OpCode == OpCodes.Callvirt) &&
            producer.Operand is MethodReference method)
        {
            string declaring = method.DeclaringType is GenericInstanceType generic
                ? generic.ElementType.FullName
                : method.DeclaringType.FullName;
            return method.Name == "get_Default" &&
                    declaring == "System.Collections.Generic.EqualityComparer`1" ||
                method.Name == "get_Ordinal" && declaring == "System.StringComparer";
        }
        return false;
    }

    private static bool IsEqualityComparerType(TypeReference type)
    {
        TypeReference element = type is GenericInstanceType instance ? instance.ElementType : type;
        return element.FullName == "System.Collections.Generic.IEqualityComparer`1";
    }

    private static string SetDiag(
        WovenSetField woven, MethodDefinition method, Instruction at, string reason)
        => $"  {woven.DeclaringType.FullName}.{woven.Field.Name} (HashSet): {reason} in " +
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

                if (handler.TryEnd is not null)
                {
                    targets.Add(handler.TryEnd);
                }

                if (handler.HandlerStart is not null)
                {
                    targets.Add(handler.HandlerStart);
                }

                if (handler.HandlerEnd is not null)
                {
                    targets.Add(handler.HandlerEnd);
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
        ModuleDefinition module,
        WeaveApi api,
        IReadOnlyDictionary<TypeDefinition, OwnerLayoutMetadata> ownerMetadata,
        IEnumerable<WovenTableRecord> wovenFields)
    {
        Dictionary<TypeDefinition, WovenTableRecord[]> recordsByType = wovenFields
            .GroupBy(record => record.DeclaringType)
            .ToDictionary(group => group.Key, group => group.ToArray());
        foreach ((TypeDefinition type, OwnerLayoutMetadata metadata) in ownerMetadata
                     .OrderBy(item => item.Key.FullName, System.StringComparer.Ordinal))
        {
            if (TotalGenericArity(type) != 0)
                continue;
            WovenTableRecord[] records = recordsByType.GetValueOrDefault(type) ?? [];
            string table = string.Join(";", records
                .OrderBy(record => record.FieldId)
                .Select(record =>
                    $"{record.FieldId}:{record.Name}:{record.Offset}:{record.Size}:{record.Tag}"));

            var attribute = new CustomAttribute(api.WovenFieldsAttributeCtor);
            attribute.ConstructorArguments.Add(
                new CustomAttributeArgument(module.TypeSystem.UInt64, metadata.LayoutId));
            attribute.ConstructorArguments.Add(
                new CustomAttributeArgument(module.TypeSystem.String, table));
            type.CustomAttributes.Add(attribute);
        }
    }

    // ------------------------------------------------------------------
    // Model
    // ------------------------------------------------------------------

    private sealed record ManifestField(
        string Name, IReadOnlyList<string> MemberPath, IReadOnlyList<string> Aliases,
        int Size, int Align, byte Tag,
        bool HasInitializer, JsonElement DefaultValue,
        ManifestReferenceContract? ReferenceContract);

    private sealed record ManifestDynamicField(
        string Name, IReadOnlyList<string> MemberPath, IReadOnlyList<string> Aliases,
        int Kind, byte ValueTag, byte ElementTag, byte KeyTag,
        bool HasInitializer, JsonElement DefaultValue,
        IReadOnlyList<ManifestLayoutLeaf> ElementLayout,
        IReadOnlyList<ManifestLayoutLeaf> KeyLayout,
        IReadOnlyList<ManifestLayoutLeaf> ValueLayout,
        ManifestReferenceContract? ReferenceContract);

    private sealed record ManifestLayoutLeaf(
        IReadOnlyList<string> Path, byte Tag, IReadOnlyList<string> Aliases,
        ManifestReferenceContract? ReferenceContract);

    private sealed record ManifestReferenceImplementer(string FullName, ulong TypeId);

    private sealed record ManifestReferenceContract(
        string DeclaredType,
        IReadOnlyList<ManifestReferenceImplementer> Implementers);

    private sealed record ManifestAggregateField(
        string Name, IReadOnlyList<string> MemberPath, IReadOnlyList<string> Aliases,
        string TypeName, bool IsValueType);

    private sealed record ParsedManifest(
        List<ManifestType> ScriptTypes,
        List<ManifestType> ReferenceTypes);

    private sealed record ManifestType(
        string FullName, ulong TypeId, IReadOnlyList<string> TypeAliases,
        List<ManifestField> FixedFields, List<ManifestDynamicField> DynamicFields,
        List<ManifestAggregateField> AggregateFields);

    /// <summary>One row of a type's <c>[AcaciaWovenFields]</c> table.</summary>
    private sealed record WovenTableRecord(
        TypeDefinition DeclaringType, uint FieldId, string Name, int Offset, int Size, byte Tag);

    /// <summary>
    /// A woven single-dimension array field: the removed backing array field plus
    /// the four forwarders its element/length/whole-array call sites now target.
    /// </summary>
    private sealed class WovenArrayField
    {
        public WovenArrayField(
            TypeDefinition declaringType, FieldDefinition field, byte elementTag,
            TypeReference elementType, ElementMarshalKind elementKind, TypeReference refTypeArg,
            bool hasInitializer)
        {
            DeclaringType = declaringType;
            Field = field;
            ElementTag = elementTag;
            ElementType = elementType;
            ElementKind = elementKind;
            RefTypeArg = refTypeArg;
            HasInitializer = hasInitializer;
        }

        public TypeDefinition DeclaringType { get; }
        public FieldDefinition Field { get; }
        public uint FieldId { get; set; }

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

        public bool HasInitializer { get; }

        /// <summary>Whether the element is a string (routed through the string element helpers).</summary>
        public bool IsStringElement => ElementKind == ElementMarshalKind.String;

        public MethodDefinition Getter { get; set; } = null!;
        public MethodDefinition Setter { get; set; } = null!;
        public MethodDefinition Length { get; set; } = null!;
        public MethodDefinition SetAll { get; set; } = null!;
        public AggregateRoleCodec? AggregateCodec { get; set; }
        public bool PreserveConstructorScratch { get; set; }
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
            TypeReference elementType, ElementMarshalKind elementKind, bool hasInitializer)
        {
            DeclaringType = declaringType;
            Field = field;
            ElementTag = elementTag;
            ElementType = elementType;
            ElementKind = elementKind;
            HasInitializer = hasInitializer;
        }

        public TypeDefinition DeclaringType { get; }
        public FieldDefinition Field { get; }
        public uint FieldId { get; set; }

        /// <summary>The dynamic tag of one element (0..12/14..16 value, 13 string, 17/18 ref).</summary>
        public byte ElementTag { get; }

        /// <summary>The imported element type; the generic argument of the view and its members.</summary>
        public TypeReference ElementType { get; }

        /// <summary>How one element is marshaled (value/string/asset-ref/node-ref/component-ref).</summary>
        public ElementMarshalKind ElementKind { get; }

        public bool HasInitializer { get; }

        /// <summary>Whether the element is a string (routed through the string element path).</summary>
        public bool IsStringElement => ElementKind == ElementMarshalKind.String;

        public FieldDefinition ShimCache { get; set; } = null!;
        public MethodDefinition ShimGetter { get; set; } = null!;
        public MethodDefinition SetAll { get; set; } = null!;
        public AggregateRoleCodec? AggregateCodec { get; set; }
        public bool PreserveConstructorScratch { get; set; }
    }

    private sealed class WovenDictionaryField
    {
        public WovenDictionaryField(
            TypeDefinition declaringType,
            FieldDefinition field,
            byte keyTag,
            byte valueTag,
            TypeReference keyType,
            TypeReference valueType,
            ElementMarshalKind keyKind,
            ElementMarshalKind valueKind,
            bool hasInitializer)
        {
            DeclaringType = declaringType;
            Field = field;
            KeyTag = keyTag;
            ValueTag = valueTag;
            KeyType = keyType;
            ValueType = valueType;
            KeyKind = keyKind;
            ValueKind = valueKind;
            HasInitializer = hasInitializer;
        }

        public TypeDefinition DeclaringType { get; }
        public FieldDefinition Field { get; }
        public uint FieldId { get; set; }
        public byte KeyTag { get; }
        public byte ValueTag { get; }
        public TypeReference KeyType { get; }
        public TypeReference ValueType { get; }
        public ElementMarshalKind KeyKind { get; }
        public ElementMarshalKind ValueKind { get; }
        public bool HasInitializer { get; }
        public FieldDefinition ShimCache { get; set; } = null!;
        public MethodDefinition ShimGetter { get; set; } = null!;
        public MethodDefinition SetAll { get; set; } = null!;
        public AggregateRoleCodec? KeyAggregateCodec { get; set; }
        public AggregateRoleCodec? ValueAggregateCodec { get; set; }
        public bool PreserveConstructorScratch { get; set; }
    }

    private sealed class WovenSetField
    {
        public WovenSetField(
            TypeDefinition declaringType,
            FieldDefinition field,
            byte elementTag,
            TypeReference elementType,
            ElementMarshalKind elementKind,
            bool hasInitializer)
        {
            DeclaringType = declaringType;
            Field = field;
            ElementTag = elementTag;
            ElementType = elementType;
            ElementKind = elementKind;
            HasInitializer = hasInitializer;
        }

        public TypeDefinition DeclaringType { get; }
        public FieldDefinition Field { get; }
        public uint FieldId { get; set; }
        public byte ElementTag { get; }
        public TypeReference ElementType { get; }
        public ElementMarshalKind ElementKind { get; }
        public bool HasInitializer { get; }
        public FieldDefinition ShimCache { get; set; } = null!;
        public MethodDefinition ShimGetter { get; set; } = null!;
        public MethodDefinition SetAll { get; set; } = null!;
        public AggregateRoleCodec? AggregateCodec { get; set; }
        public bool PreserveConstructorScratch { get; set; }
    }

    private sealed class AggregateRoleCodec
    {
        public AggregateRoleCodec(
            string roleName,
            TypeReference valueType,
            IReadOnlyList<ManifestLayoutLeaf> layout)
        {
            RoleName = roleName;
            ValueType = valueType;
            Layout = layout;
        }

        public string RoleName { get; }
        public TypeReference ValueType { get; }
        public IReadOnlyList<ManifestLayoutLeaf> Layout { get; }
        public bool ContainsSerializedReferences =>
            Layout.Any(leaf => leaf.Tag == SerializedReferenceRidTypeTag);
        public MethodDefinition Encode { get; set; } = null!;
        public MethodDefinition Decode { get; set; } = null!;
    }

    private sealed class WovenField
    {
        public WovenField(
            TypeDefinition declaringType, FieldDefinition field, int offset, int size, byte tag,
            FieldWeaveKind kind, TypeReference? referenceElement, bool hasInitializer)
        {
            DeclaringType = declaringType;
            Field = field;
            StorageName = field.Name;
            Offset = offset;
            Size = size;
            Tag = tag;
            Kind = kind;
            ReferenceElement = referenceElement;
            HasInitializer = hasInitializer;
        }

        public TypeDefinition DeclaringType { get; }
        public FieldDefinition Field { get; }
        public uint FieldId { get; set; }
        public string StorageName { get; set; }
        public int Offset { get; }
        public int Size { get; }
        public byte Tag { get; }
        public FieldWeaveKind Kind { get; }
        public bool HasInitializer { get; }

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
            ReadFixedField = ResolveScriptMethod(module, "ReadFixedField");
            WriteFixedField = ResolveScriptMethod(module, "WriteFixedField");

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
            ReadSerializedReferenceField = ResolveScriptMethod(
                module, "ReadSerializedReferenceField");
            WriteSerializedReferenceField = ResolveScriptMethod(
                module, "WriteSerializedReferenceField");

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
            ReadSerializedReferenceArrayElement = ResolveScriptMethod(
                module, "ReadSerializedReferenceArrayElement");
            WriteSerializedReferenceArrayElement = ResolveScriptMethod(
                module, "WriteSerializedReferenceArrayElement");
            WriteWholeSerializedReferenceArray = ResolveScriptMethod(
                module, "WriteWholeSerializedReferenceArray");
            ReadReferenceAggregateArrayLength = ResolveScriptMethod(
                module, "ReadReferenceAggregateArrayLength");
            ReadReferenceAggregateArrayElement = ResolveScriptMethod(
                module, "ReadReferenceAggregateArrayElement");
            WriteReferenceAggregateArrayElement = ResolveScriptMethod(
                module, "WriteReferenceAggregateArrayElement");
            WriteWholeReferenceAggregateArray = ResolveScriptMethod(
                module, "WriteWholeReferenceAggregateArray");
            ReadAggregateArrayElement = ResolveScriptMethod(module, "ReadAggregateArrayElement");
            WriteAggregateArrayElement = ResolveScriptMethod(module, "WriteAggregateArrayElement");
            WriteWholeAggregateArray = ResolveScriptMethod(module, "WriteWholeAggregateArray");
            IsDynamicCollectionNull = ResolveScriptMethod(module, "IsDynamicCollectionNull");

            BeginAggregateWrite = ResolveScriptStaticMethod(module, "BeginAggregateWrite");
            BeginAggregateRead = ResolveScriptStaticMethod(module, "BeginAggregateRead");
            BeginAggregateReferenceWrite = ResolveScriptStaticMethod(
                module, "BeginAggregateReferenceWrite");
            BeginAggregateReferenceRead = ResolveScriptStaticMethod(
                module, "BeginAggregateReferenceRead");
            TypeDefinition scriptDefinition = ResolveEngineType(module, AcaciaScriptFullName, out _);
            AggregateFieldWriterDef = scriptDefinition.NestedTypes.FirstOrDefault(
                type => type.Name == "AggregateFieldWriter")
                ?? throw new WeaverException(
                    $"'{AcaciaScriptFullName}' has no nested AggregateFieldWriter type; the referenced " +
                    "engine assembly predates schema-v3 aggregate weaving.");
            AggregateFieldReaderDef = scriptDefinition.NestedTypes.FirstOrDefault(
                type => type.Name == "AggregateFieldReader")
                ?? throw new WeaverException(
                    $"'{AcaciaScriptFullName}' has no nested AggregateFieldReader type; the referenced " +
                    "engine assembly predates schema-v3 aggregate weaving.");
            AggregateWriterWrite = ImportNestedMethod(module, AggregateFieldWriterDef, "Write");
            AggregateWriterWriteAssetRef = ImportNestedMethod(module, AggregateFieldWriterDef, "WriteAssetRef");
            AggregateWriterWriteNode = ImportNestedMethod(module, AggregateFieldWriterDef, "WriteNode");
            AggregateWriterWriteComponent = ImportNestedMethod(module, AggregateFieldWriterDef, "WriteComponent");
            AggregateWriterWriteSerializedReference = ImportNestedMethod(
                module, AggregateFieldWriterDef, "WriteSerializedReference");
            AggregateWriterFinish = ImportNestedMethod(module, AggregateFieldWriterDef, "Finish");
            AggregateWriterFinishReference = ImportNestedMethod(
                module, AggregateFieldWriterDef, "FinishReference");
            AggregateReaderRead = ImportNestedMethod(module, AggregateFieldReaderDef, "Read");
            AggregateReaderReadAssetRef = ImportNestedMethod(module, AggregateFieldReaderDef, "ReadAssetRef");
            AggregateReaderReadNode = ImportNestedMethod(module, AggregateFieldReaderDef, "ReadNode");
            AggregateReaderReadComponent = ImportNestedMethod(module, AggregateFieldReaderDef, "ReadComponent");
            AggregateReaderReadSerializedReference = ImportNestedMethod(
                module, AggregateFieldReaderDef, "ReadSerializedReference");
            AggregateReaderFinish = ImportNestedMethod(module, AggregateFieldReaderDef, "Finish");

            BeginAggregateRootWrite = ResolveScriptMethod(module, "BeginAggregateRootWrite");
            CommitAggregateRootWrite = ResolveScriptMethod(module, "CommitAggregateRootWrite");
            AggregateRootWriteBatchDef = scriptDefinition.NestedTypes.FirstOrDefault(
                type => type.Name == "AggregateRootWriteBatch")
                ?? throw new WeaverException(
                    $"'{AcaciaScriptFullName}' has no nested AggregateRootWriteBatch type; the referenced " +
                    "engine assembly predates atomic aggregate-root writes.");
            AggregateRootStageValue = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageValue");
            AggregateRootStageAssetRef = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageAssetRef");
            AggregateRootStageNodeRef = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageNodeRef");
            AggregateRootStageComponentRef = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageComponentRef");
            AggregateRootStageSerializedReference = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageSerializedReference");
            AggregateRootStageString = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageString");
            AggregateRootStageArrayValue = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageArrayValue");
            AggregateRootStageArrayStrings = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageArrayStrings");
            AggregateRootStageArrayAssetRefs = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageArrayAssetRefs");
            AggregateRootStageArrayNodeRefs = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageArrayNodeRefs");
            AggregateRootStageArrayComponentRefs = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageArrayComponentRefs");
            AggregateRootStageArrayAggregate = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageArrayAggregate");
            AggregateRootStageArrayReferenceAggregate = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageArrayReferenceAggregate");
            AggregateRootStageArraySerializedReferences = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageArraySerializedReferences");
            AggregateRootStageListValue = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageListValue");
            AggregateRootStageListStrings = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageListStrings");
            AggregateRootStageListAssetRefs = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageListAssetRefs");
            AggregateRootStageListNodeRefs = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageListNodeRefs");
            AggregateRootStageListComponentRefs = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageListComponentRefs");
            AggregateRootStageListAggregate = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageListAggregate");
            AggregateRootStageListReferenceAggregate = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageListReferenceAggregate");
            AggregateRootStageListSerializedReferences = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageListSerializedReferences");
            AggregateRootStageDictionaryValue = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageDictionaryValue");
            AggregateRootStageDictionaryAssetRefs = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageDictionaryAssetRefs");
            AggregateRootStageDictionaryNodeRefs = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageDictionaryNodeRefs");
            AggregateRootStageDictionaryComponentRefs = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageDictionaryComponentRefs");
            AggregateRootStageDictionaryAggregate = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageDictionaryAggregate");
            AggregateRootStageDictionaryReferenceAggregate = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageDictionaryReferenceAggregate");
            AggregateRootStageDictionarySerializedReferences = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageDictionarySerializedReferences");
            AggregateRootStageHashSetValue = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageHashSetValue");
            AggregateRootStageHashSetAssetRefs = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageHashSetAssetRefs");
            AggregateRootStageHashSetNodeRefs = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageHashSetNodeRefs");
            AggregateRootStageHashSetComponentRefs = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageHashSetComponentRefs");
            AggregateRootStageHashSetAggregate = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageHashSetAggregate");
            AggregateRootStageHashSetReferenceAggregate = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageHashSetReferenceAggregate");
            AggregateRootStageHashSetSerializedReferences = ImportNestedMethod(
                module, AggregateRootWriteBatchDef, "StageHashSetSerializedReferences");

            // The woven List<T> live view (AcaciaScriptList`1) and the AcaciaScript
            // helpers its shim getters and set-all forwarders call. The view type
            // definition drives member lookup, the interface closure, and the nested
            // struct enumerator; a weave with no list fields never emits a call.
            CreateListShim = ResolveScriptMethod(module, "CreateListShim");
            CreateAggregateListShim = ResolveScriptMethod(module, "CreateAggregateListShim");
            WriteWholeListValue = ResolveScriptMethod(module, "WriteWholeListValue");
            WriteWholeAggregateList = ResolveScriptMethod(module, "WriteWholeAggregateList");
            WriteWholeListStrings = ResolveScriptMethod(module, "WriteWholeListStrings");

            // Reference-element list shims. Each ref factory is generic over the element
            // type and bakes the tag plus the resolve/extract marshaling delegates, so its
            // getter emission passes only the field name. The whole-list ref writers are
            // generic over the element type and take (name, List<E>).
            CreateAssetRefListShim = ResolveScriptMethod(module, "CreateAssetRefListShim");
            CreateNodeRefListShim = ResolveScriptMethod(module, "CreateNodeRefListShim");
            CreateComponentRefListShim = ResolveScriptMethod(module, "CreateComponentRefListShim");
            CreateSerializedReferenceListShim = ResolveScriptMethod(
                module, "CreateSerializedReferenceListShim");
            CreateReferenceAggregateListShim = ResolveScriptMethod(
                module, "CreateReferenceAggregateListShim");
            WriteWholeListAssetRefs = ResolveScriptMethod(module, "WriteWholeListAssetRefs");
            WriteWholeListNodeRefs = ResolveScriptMethod(module, "WriteWholeListNodeRefs");
            WriteWholeListComponentRefs = ResolveScriptMethod(module, "WriteWholeListComponentRefs");
            WriteWholeSerializedReferenceList = ResolveScriptMethod(
                module, "WriteWholeSerializedReferenceList");
            WriteWholeReferenceAggregateList = ResolveScriptMethod(
                module, "WriteWholeReferenceAggregateList");
            TypeDefinition listViewDef = ResolveEngineType(module, AcaciaScriptListOpenTypeName, out _);
            AcaciaScriptListDef = listViewDef;
            AcaciaScriptListEnumeratorDef = listViewDef.NestedTypes.First(t => t.Name == "Enumerator");
            ListGetEnumerator = listViewDef.Methods.First(
                m => m.Name == "GetEnumerator" && !m.IsStatic && m.Parameters.Count == 0);

            var closure = new HashSet<string>(System.StringComparer.Ordinal);
            CollectInterfaceClosure(listViewDef, closure);
            ShimInterfaceClosure = closure;

            CreateDictionaryShim = ResolveScriptMethod(module, "CreateDictionaryShim");
            CreateAggregateDictionaryShim = ResolveScriptMethod(module, "CreateAggregateDictionaryShim");
            CreateAssetRefDictionaryShim = ResolveScriptMethod(module, "CreateAssetRefDictionaryShim");
            CreateNodeRefDictionaryShim = ResolveScriptMethod(module, "CreateNodeRefDictionaryShim");
            CreateComponentRefDictionaryShim = ResolveScriptMethod(module, "CreateComponentRefDictionaryShim");
            CreateSerializedReferenceDictionaryValueShim = ResolveScriptMethod(
                module, "CreateSerializedReferenceDictionaryValueShim");
            CreateReferenceAggregateDictionaryValueShim = ResolveScriptMethod(
                module, "CreateReferenceAggregateDictionaryValueShim");
            WriteWholeDictionaryValue = ResolveScriptMethod(module, "WriteWholeDictionaryValue");
            WriteWholeAggregateDictionary = ResolveScriptMethod(module, "WriteWholeAggregateDictionary");
            WriteWholeDictionaryAssetRefs = ResolveScriptMethod(module, "WriteWholeDictionaryAssetRefs");
            WriteWholeDictionaryNodeRefs = ResolveScriptMethod(module, "WriteWholeDictionaryNodeRefs");
            WriteWholeDictionaryComponentRefs = ResolveScriptMethod(module, "WriteWholeDictionaryComponentRefs");
            WriteWholeSerializedReferenceDictionary = ResolveScriptMethod(
                module, "WriteWholeSerializedReferenceDictionary");
            WriteWholeReferenceAggregateDictionary = ResolveScriptMethod(
                module, "WriteWholeReferenceAggregateDictionary");

            TypeDefinition dictionaryViewDef = ResolveEngineType(
                module, AcaciaScriptDictionaryOpenTypeName, out _);
            AcaciaScriptDictionaryDef = dictionaryViewDef;
            AcaciaScriptDictionaryEnumeratorDef = dictionaryViewDef.NestedTypes.First(
                t => t.Name == "Enumerator");
            AcaciaScriptDictionaryKeyCollectionDef = dictionaryViewDef.NestedTypes.First(
                t => t.Name == "KeyCollection");
            AcaciaScriptDictionaryValueCollectionDef = dictionaryViewDef.NestedTypes.First(
                t => t.Name == "ValueCollection");
            AcaciaScriptDictionaryKeyEnumeratorDef =
                AcaciaScriptDictionaryKeyCollectionDef.NestedTypes.First(t => t.Name == "Enumerator");
            AcaciaScriptDictionaryValueEnumeratorDef =
                AcaciaScriptDictionaryValueCollectionDef.NestedTypes.First(t => t.Name == "Enumerator");
            DictionaryGetEnumerator = dictionaryViewDef.Methods.First(
                m => m.Name == "GetEnumerator" && !m.IsStatic && m.Parameters.Count == 0);
            DictionaryKeyGetEnumerator = AcaciaScriptDictionaryKeyCollectionDef.Methods.First(
                m => m.Name == "GetEnumerator" && !m.IsStatic && m.Parameters.Count == 0);
            DictionaryValueGetEnumerator = AcaciaScriptDictionaryValueCollectionDef.Methods.First(
                m => m.Name == "GetEnumerator" && !m.IsStatic && m.Parameters.Count == 0);

            var dictionaryClosure = new HashSet<string>(System.StringComparer.Ordinal);
            CollectInterfaceClosure(dictionaryViewDef, dictionaryClosure);
            DictionaryShimInterfaceClosure = dictionaryClosure;
            var dictionaryKeyClosure = new HashSet<string>(System.StringComparer.Ordinal);
            CollectInterfaceClosure(AcaciaScriptDictionaryKeyCollectionDef, dictionaryKeyClosure);
            DictionaryKeyInterfaceClosure = dictionaryKeyClosure;
            var dictionaryValueClosure = new HashSet<string>(System.StringComparer.Ordinal);
            CollectInterfaceClosure(AcaciaScriptDictionaryValueCollectionDef, dictionaryValueClosure);
            DictionaryValueInterfaceClosure = dictionaryValueClosure;

            CreateHashSetShim = ResolveScriptMethod(module, "CreateHashSetShim");
            CreateAggregateHashSetShim = ResolveScriptMethod(module, "CreateAggregateHashSetShim");
            CreateAssetRefHashSetShim = ResolveScriptMethod(module, "CreateAssetRefHashSetShim");
            CreateNodeRefHashSetShim = ResolveScriptMethod(module, "CreateNodeRefHashSetShim");
            CreateComponentRefHashSetShim = ResolveScriptMethod(module, "CreateComponentRefHashSetShim");
            CreateSerializedReferenceHashSetShim = ResolveScriptMethod(
                module, "CreateSerializedReferenceHashSetShim");
            CreateReferenceAggregateHashSetShim = ResolveScriptMethod(
                module, "CreateReferenceAggregateHashSetShim");
            WriteWholeHashSetValue = ResolveScriptMethod(module, "WriteWholeHashSetValue");
            WriteWholeAggregateHashSet = ResolveScriptMethod(module, "WriteWholeAggregateHashSet");
            WriteWholeHashSetAssetRefs = ResolveScriptMethod(module, "WriteWholeHashSetAssetRefs");
            WriteWholeHashSetNodeRefs = ResolveScriptMethod(module, "WriteWholeHashSetNodeRefs");
            WriteWholeHashSetComponentRefs = ResolveScriptMethod(module, "WriteWholeHashSetComponentRefs");
            WriteWholeSerializedReferenceHashSet = ResolveScriptMethod(
                module, "WriteWholeSerializedReferenceHashSet");
            WriteWholeReferenceAggregateHashSet = ResolveScriptMethod(
                module, "WriteWholeReferenceAggregateHashSet");

            TypeDefinition hashSetViewDef = ResolveEngineType(module, AcaciaScriptHashSetOpenTypeName, out _);
            AcaciaScriptHashSetDef = hashSetViewDef;
            AcaciaScriptHashSetEnumeratorDef = hashSetViewDef.NestedTypes.First(t => t.Name == "Enumerator");
            HashSetGetEnumerator = hashSetViewDef.Methods.First(
                m => m.Name == "GetEnumerator" && !m.IsStatic && m.Parameters.Count == 0);
            var hashSetClosure = new HashSet<string>(System.StringComparer.Ordinal);
            CollectInterfaceClosure(hashSetViewDef, hashSetClosure);
            HashSetShimInterfaceClosure = hashSetClosure;
        }

        public MethodReference ReadFixedField { get; }
        public MethodReference WriteFixedField { get; }
        public MethodReference WovenFieldsAttributeCtor { get; }
        public MethodReference ReadAssetRefField { get; }
        public MethodReference WriteAssetRefField { get; }
        public MethodReference ReadNodeRefField { get; }
        public MethodReference WriteNodeRefField { get; }
        public MethodReference ReadComponentRefField { get; }
        public MethodReference WriteComponentRefField { get; }
        public MethodReference ReadSerializedReferenceField { get; }
        public MethodReference WriteSerializedReferenceField { get; }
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
        public MethodReference ReadSerializedReferenceArrayElement { get; }
        public MethodReference WriteSerializedReferenceArrayElement { get; }
        public MethodReference WriteWholeSerializedReferenceArray { get; }
        public MethodReference ReadReferenceAggregateArrayLength { get; }
        public MethodReference ReadReferenceAggregateArrayElement { get; }
        public MethodReference WriteReferenceAggregateArrayElement { get; }
        public MethodReference WriteWholeReferenceAggregateArray { get; }
        public MethodReference ReadAggregateArrayElement { get; }
        public MethodReference WriteAggregateArrayElement { get; }
        public MethodReference WriteWholeAggregateArray { get; }
        public MethodReference IsDynamicCollectionNull { get; }
        public MethodReference BeginAggregateWrite { get; }
        public MethodReference BeginAggregateRead { get; }
        public MethodReference BeginAggregateReferenceWrite { get; }
        public MethodReference BeginAggregateReferenceRead { get; }
        public TypeDefinition AggregateFieldWriterDef { get; }
        public TypeDefinition AggregateFieldReaderDef { get; }
        public MethodReference AggregateWriterWrite { get; }
        public MethodReference AggregateWriterWriteAssetRef { get; }
        public MethodReference AggregateWriterWriteNode { get; }
        public MethodReference AggregateWriterWriteComponent { get; }
        public MethodReference AggregateWriterWriteSerializedReference { get; }
        public MethodReference AggregateWriterFinish { get; }
        public MethodReference AggregateWriterFinishReference { get; }
        public MethodReference AggregateReaderRead { get; }
        public MethodReference AggregateReaderReadAssetRef { get; }
        public MethodReference AggregateReaderReadNode { get; }
        public MethodReference AggregateReaderReadComponent { get; }
        public MethodReference AggregateReaderReadSerializedReference { get; }
        public MethodReference AggregateReaderFinish { get; }
        public MethodReference BeginAggregateRootWrite { get; }
        public MethodReference CommitAggregateRootWrite { get; }
        public TypeDefinition AggregateRootWriteBatchDef { get; }
        public MethodReference AggregateRootStageValue { get; }
        public MethodReference AggregateRootStageAssetRef { get; }
        public MethodReference AggregateRootStageNodeRef { get; }
        public MethodReference AggregateRootStageComponentRef { get; }
        public MethodReference AggregateRootStageSerializedReference { get; }
        public MethodReference AggregateRootStageString { get; }
        public MethodReference AggregateRootStageArrayValue { get; }
        public MethodReference AggregateRootStageArrayStrings { get; }
        public MethodReference AggregateRootStageArrayAssetRefs { get; }
        public MethodReference AggregateRootStageArrayNodeRefs { get; }
        public MethodReference AggregateRootStageArrayComponentRefs { get; }
        public MethodReference AggregateRootStageArrayAggregate { get; }
        public MethodReference AggregateRootStageArrayReferenceAggregate { get; }
        public MethodReference AggregateRootStageArraySerializedReferences { get; }
        public MethodReference AggregateRootStageListValue { get; }
        public MethodReference AggregateRootStageListStrings { get; }
        public MethodReference AggregateRootStageListAssetRefs { get; }
        public MethodReference AggregateRootStageListNodeRefs { get; }
        public MethodReference AggregateRootStageListComponentRefs { get; }
        public MethodReference AggregateRootStageListAggregate { get; }
        public MethodReference AggregateRootStageListReferenceAggregate { get; }
        public MethodReference AggregateRootStageListSerializedReferences { get; }
        public MethodReference AggregateRootStageDictionaryValue { get; }
        public MethodReference AggregateRootStageDictionaryAssetRefs { get; }
        public MethodReference AggregateRootStageDictionaryNodeRefs { get; }
        public MethodReference AggregateRootStageDictionaryComponentRefs { get; }
        public MethodReference AggregateRootStageDictionaryAggregate { get; }
        public MethodReference AggregateRootStageDictionaryReferenceAggregate { get; }
        public MethodReference AggregateRootStageDictionarySerializedReferences { get; }
        public MethodReference AggregateRootStageHashSetValue { get; }
        public MethodReference AggregateRootStageHashSetAssetRefs { get; }
        public MethodReference AggregateRootStageHashSetNodeRefs { get; }
        public MethodReference AggregateRootStageHashSetComponentRefs { get; }
        public MethodReference AggregateRootStageHashSetAggregate { get; }
        public MethodReference AggregateRootStageHashSetReferenceAggregate { get; }
        public MethodReference AggregateRootStageHashSetSerializedReferences { get; }
        public MethodReference CreateListShim { get; }
        public MethodReference CreateAggregateListShim { get; }
        public MethodReference WriteWholeListValue { get; }
        public MethodReference WriteWholeAggregateList { get; }
        public MethodReference WriteWholeListStrings { get; }
        public MethodReference CreateAssetRefListShim { get; }
        public MethodReference CreateNodeRefListShim { get; }
        public MethodReference CreateComponentRefListShim { get; }
        public MethodReference CreateSerializedReferenceListShim { get; }
        public MethodReference CreateReferenceAggregateListShim { get; }
        public MethodReference WriteWholeListAssetRefs { get; }
        public MethodReference WriteWholeListNodeRefs { get; }
        public MethodReference WriteWholeListComponentRefs { get; }
        public MethodReference WriteWholeSerializedReferenceList { get; }
        public MethodReference WriteWholeReferenceAggregateList { get; }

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
        public MethodReference CreateDictionaryShim { get; }
        public MethodReference CreateAggregateDictionaryShim { get; }
        public MethodReference CreateAssetRefDictionaryShim { get; }
        public MethodReference CreateNodeRefDictionaryShim { get; }
        public MethodReference CreateComponentRefDictionaryShim { get; }
        public MethodReference CreateSerializedReferenceDictionaryValueShim { get; }
        public MethodReference CreateReferenceAggregateDictionaryValueShim { get; }
        public MethodReference WriteWholeDictionaryValue { get; }
        public MethodReference WriteWholeAggregateDictionary { get; }
        public MethodReference WriteWholeDictionaryAssetRefs { get; }
        public MethodReference WriteWholeDictionaryNodeRefs { get; }
        public MethodReference WriteWholeDictionaryComponentRefs { get; }
        public MethodReference WriteWholeSerializedReferenceDictionary { get; }
        public MethodReference WriteWholeReferenceAggregateDictionary { get; }
        public TypeDefinition AcaciaScriptDictionaryDef { get; }
        public TypeDefinition AcaciaScriptDictionaryEnumeratorDef { get; }
        public TypeDefinition AcaciaScriptDictionaryKeyCollectionDef { get; }
        public TypeDefinition AcaciaScriptDictionaryValueCollectionDef { get; }
        public TypeDefinition AcaciaScriptDictionaryKeyEnumeratorDef { get; }
        public TypeDefinition AcaciaScriptDictionaryValueEnumeratorDef { get; }
        public MethodDefinition DictionaryGetEnumerator { get; }
        public MethodDefinition DictionaryKeyGetEnumerator { get; }
        public MethodDefinition DictionaryValueGetEnumerator { get; }
        public HashSet<string> DictionaryShimInterfaceClosure { get; }
        public HashSet<string> DictionaryKeyInterfaceClosure { get; }
        public HashSet<string> DictionaryValueInterfaceClosure { get; }
        public MethodReference CreateHashSetShim { get; }
        public MethodReference CreateAggregateHashSetShim { get; }
        public MethodReference CreateAssetRefHashSetShim { get; }
        public MethodReference CreateNodeRefHashSetShim { get; }
        public MethodReference CreateComponentRefHashSetShim { get; }
        public MethodReference CreateSerializedReferenceHashSetShim { get; }
        public MethodReference CreateReferenceAggregateHashSetShim { get; }
        public MethodReference WriteWholeHashSetValue { get; }
        public MethodReference WriteWholeAggregateHashSet { get; }
        public MethodReference WriteWholeHashSetAssetRefs { get; }
        public MethodReference WriteWholeHashSetNodeRefs { get; }
        public MethodReference WriteWholeHashSetComponentRefs { get; }
        public MethodReference WriteWholeSerializedReferenceHashSet { get; }
        public MethodReference WriteWholeReferenceAggregateHashSet { get; }
        public TypeDefinition AcaciaScriptHashSetDef { get; }
        public TypeDefinition AcaciaScriptHashSetEnumeratorDef { get; }
        public MethodDefinition HashSetGetEnumerator { get; }
        public HashSet<string> HashSetShimInterfaceClosure { get; }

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

        private static MethodReference ResolveScriptStaticMethod(ModuleDefinition module, string name)
        {
            TypeDefinition scriptType = ResolveEngineType(module, AcaciaScriptFullName, out bool local);
            MethodDefinition method = scriptType.Methods.FirstOrDefault(
                candidate => candidate.Name == name && candidate.IsStatic)
                ?? throw new WeaverException(
                    $"'{AcaciaScriptFullName}' has no static method '{name}'; the referenced engine " +
                    "assembly predates schema-v3 aggregate weaving.");
            return local ? method : module.ImportReference(method);
        }

        private static MethodReference ImportNestedMethod(
            ModuleDefinition module, TypeDefinition type, string name)
        {
            MethodDefinition method = type.Methods.FirstOrDefault(candidate => candidate.Name == name)
                ?? throw new WeaverException(
                    $"'{type.FullName}' has no method '{name}'; the referenced engine assembly " +
                    "predates schema-v3 aggregate weaving.");
            return type.Module == module ? method : module.ImportReference(method);
        }

        private static MethodReference ResolveWovenFieldsAttributeCtor(ModuleDefinition module)
        {
            TypeDefinition attributeType = ResolveEngineType(
                module, WovenFieldsAttributeFullName, out bool local);
            MethodDefinition ctor = attributeType.Methods.FirstOrDefault(
                m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 2 &&
                    m.Parameters[0].ParameterType.MetadataType == MetadataType.UInt64 &&
                    m.Parameters[1].ParameterType.MetadataType == MetadataType.String)
                ?? throw new WeaverException(
                    $"'{WovenFieldsAttributeFullName}' has no layout-and-fields constructor; the referenced " +
                    "engine assembly predates the field weaver.");
            return local ? ctor : module.ImportReference(ctor);
        }

        // The engine defines these types. When the engine weaves itself the types
        // live in the module being rewritten (no self-reference to resolve);
        // otherwise they come from the referenced engine implementation assembly.
        internal static TypeDefinition ResolveEngineType(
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
