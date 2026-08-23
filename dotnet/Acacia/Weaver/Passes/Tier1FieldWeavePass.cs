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
/// layout the shipped metadata compiler runs, so the woven property offset, the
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
    private const string AcaciaScriptFullName = ManagedTypeNames.AcaciaScript;
    private const string AcaciaReferenceObjectFullName =
        ManagedTypeNames.AcaciaReferenceObject;
    private const string ManifestTypeFullName = "Acacia.Generated.EcsFieldManifest";
    private const string ManifestConstName = "Json";
    private const string ReservedScriptMetadataPath = "__acacia";
    private const string WovenFieldsAttributeFullName = ManagedTypeNames.AcaciaWovenFieldsAttribute;

    /// <summary>
    /// ECS value type tags occupy 0..12 and 14..16; reference tags sit above: asset
    /// (17) and node/component world references (18). A value field is blob-backed with a
    /// direct unaligned read/write; a reference field is a 16-byte GUID slot that
    /// materializes its target through the typed reference helpers. Both are woven.
    /// </summary>
    private const byte MaxCoreValueTypeTag = 12;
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
    /// Dictionaries (kind 3) and sets (kind 4) use their own live native-backed views.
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
    /// The largest scalar array element tag. An array element takes the scalar path when its
    /// dynamic element tag is a fixed unmanaged scalar (0..12, plus sbyte 14,
    /// ushort 15, char 16) or a string (13) — the same scalars a top-level dynamic
    /// string field or a value blob field is woven from. Reference-element arrays
    /// (tags 17/18) are classified separately and woven through typed reference helpers.
    /// </summary>
    private const byte MaxDynamicScalarTag = 16;

    /// <summary>
    /// Dynamic collection role tag for a recursively flattened serializable struct.
    /// Its exact leaf order and tags come from the v1 role layout.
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

    private const string NodeFullName = ManagedTypeNames.Node;
    private const string ComponentFullName = ManagedTypeNames.Component;
    private const string AssetRefOpenTypeName = ManagedTypeNames.AssetRef;
    private const string StringFullName = "System.String";
    private const string ScriptStringFieldCacheFullName = ManagedTypeNames.ScriptStringFieldCache;
    private const string AcaciaScriptListOpenTypeName = ManagedTypeNames.AcaciaScriptList;
    private const string AcaciaScriptDictionaryOpenTypeName = ManagedTypeNames.AcaciaScriptDictionary;
    private const string AcaciaScriptHashSetOpenTypeName = ManagedTypeNames.AcaciaScriptHashSet;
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
                !IsExactEngineType(asset.ElementType, AssetRefOpenTypeName) ||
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

}
