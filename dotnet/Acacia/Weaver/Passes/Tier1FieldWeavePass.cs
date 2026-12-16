using Acacia.Shared;
using Acacia.Weaver.ShippedMetadata;
using Mono.Cecil;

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
    private const string AcaciaReferenceObjectFullName = ManagedTypeNames.AcaciaReferenceObject;
    private const string ManifestTypeFullName = "Acacia.Generated.EcsFieldManifest";
    private const string ManifestConstName = "Json";
    private const string InheritableBasesConstName = "InheritableBasesJson";
    private const string WovenFieldsAttributeFullName = ManagedTypeNames.AcaciaWovenFieldsAttribute;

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
    private const string DictionaryKeyCollectionFullName = "System.Collections.Generic.Dictionary`2/KeyCollection";
    private const string DictionaryValueCollectionFullName = "System.Collections.Generic.Dictionary`2/ValueCollection";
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

        /// <summary>
        /// Component world ref (tag 18): <c>ReadComponentRefField&lt;T&gt;</c> / <c>WriteComponentRefField</c>.
        /// </summary>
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
        CanonicalReferenceContract? referenceContract = null
    )
    {
        if (elementTag == ScriptFieldTagContract.String)
        {
            return (ElementMarshalKind.String, elementType);
        }

        if (elementTag <= ScriptFieldTagContract.MaxDynamicScalarTag)
        {
            return (ElementMarshalKind.Value, elementType);
        }

        if (elementTag == ScriptFieldTagContract.Aggregate)
        {
            return (ElementMarshalKind.Aggregate, elementType);
        }

        if (elementTag == ScriptFieldTagContract.AssetRef)
        {
            if (
                elementType is not GenericInstanceType asset
                || !IsExactEngineType(asset.ElementType, AssetRefOpenTypeName)
                || asset.GenericArguments.Count != 1
            )
            {
                throw new WeaverException(
                    $"field '{field.FullName}' has a collection element tagged as an asset reference "
                        + $"(tag {ScriptFieldTagContract.AssetRef}) but its element type is "
                        + $"'{elementType.FullName}', not an AssetRef<T>. The generated manifest and the "
                        + "compiled assembly are out of step; rebuild."
                );
            }

            return (ElementMarshalKind.AssetRef, asset.GenericArguments[0]);
        }

        if (elementTag == ScriptFieldTagContract.ReferenceRid)
        {
            ValidateCompiledReferenceContract(
                elementType,
                referenceContract,
                $"dynamic collection field '{field.FullName}'"
            );
            return (ElementMarshalKind.SerializedReference, elementType);
        }

        if (elementTag == ScriptFieldTagContract.WorldRef)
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
                $"field '{field.FullName}' has a collection element tagged as a world reference "
                    + $"(tag {ScriptFieldTagContract.WorldRef}) but its element type '{elementType.FullName}' "
                    + "is neither a Node nor a Component. The generated manifest and the compiled assembly "
                    + "are out of step; rebuild."
            );
        }

        throw new WeaverException(
            $"field '{field.FullName}' carries unknown collection element tag {elementTag}; the source "
                + "generator and the weaver are out of step."
        );
    }

    private static void ValidateCompiledReferenceContract(
        TypeReference compiledType,
        CanonicalReferenceContract? referenceContract,
        string site
    )
    {
        TypeDefinition? definition = SafeResolve(compiledType);
        if (
            referenceContract is null
            || definition is null
            || definition.IsValueType
            || !string.Equals(
                CanonicalCecilTypeName(definition),
                referenceContract.DeclaredType,
                StringComparison.Ordinal
            )
        )
        {
            throw new WeaverException(
                $"{site} carries serialized-reference RID tag {ScriptFieldTagContract.ReferenceRid}, but "
                    + $"compiled type '{compiledType.FullName}' does not exactly match manifest contract "
                    + $"'{referenceContract?.DeclaredType ?? "<missing>"}'. The generated manifest and "
                    + "compiled assembly are out of step; rebuild."
            );
        }
    }

    public string Name => "tier1-field-weave";
}
