using Acacia.Shared;
using Acacia.Weaver.ShippedMetadata;
using Mono.Cecil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static void StampWovenFieldAttributes(
        ModuleDefinition module,
        WeaveApi api,
        IReadOnlyList<CanonicalTypeMetadata> manifestTypes
    )
    {
        foreach (
            CanonicalTypeMetadata manifestType in manifestTypes.OrderBy(
                item => item.FullName,
                System.StringComparer.Ordinal
            )
        )
        {
            TypeDefinition type = ResolveLocalManifestTypeDefinition(module, manifestType);

            var attribute = new CustomAttribute(api.WovenFieldsAttributeCtor);
            attribute.ConstructorArguments.Add(
                new CustomAttributeArgument(module.TypeSystem.UInt64, manifestType.TypeId)
            );
            attribute.ConstructorArguments.Add(
                new CustomAttributeArgument(module.TypeSystem.UInt64, manifestType.LayoutFingerprint)
            );
            attribute.ConstructorArguments.Add(
                new CustomAttributeArgument(module.TypeSystem.String, manifestType.WovenFieldTable)
            );
            type.CustomAttributes.Add(attribute);
        }
    }

    // ------------------------------------------------------------------
    // Model
    // ------------------------------------------------------------------

    /// <summary>
    /// A woven single-dimension array field: the removed backing array field plus
    /// the four forwarders its element/length/whole-array call sites now target.
    /// </summary>
    private sealed class WovenArrayField
    {
        public WovenArrayField(
            TypeDefinition declaringType,
            FieldDefinition field,
            byte elementTag,
            TypeReference elementType,
            ElementMarshalKind elementKind,
            TypeReference refTypeArg,
            bool hasInitializer
        )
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

        /// <summary>
        /// The whole array, null kept, for a <c>[Reference]</c> implementer's field handed on as
        /// an <c>IReadOnlyList&lt;T&gt;</c> argument; null where the field has no snapshot.
        /// </summary>
        public MethodDefinition? Snapshot { get; set; }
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
            TypeDefinition declaringType,
            FieldDefinition field,
            byte elementTag,
            TypeReference elementType,
            ElementMarshalKind elementKind,
            bool hasInitializer
        )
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
            bool hasInitializer
        )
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
            bool hasInitializer
        )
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
            IReadOnlyList<CanonicalAggregateLeaf> layout
        )
        {
            RoleName = roleName;
            ValueType = valueType;
            Layout = layout;
        }

        public string RoleName { get; }
        public TypeReference ValueType { get; }
        public IReadOnlyList<CanonicalAggregateLeaf> Layout { get; }
        public bool ContainsSerializedReferences => Layout.Any(leaf => leaf.Tag == ScriptFieldTagContract.ReferenceRid);
        public MethodDefinition Encode { get; set; } = null!;
        public MethodDefinition Decode { get; set; } = null!;
    }

    private sealed class WovenField
    {
        public WovenField(
            TypeDefinition declaringType,
            FieldDefinition field,
            int offset,
            int size,
            byte tag,
            FieldWeaveKind kind,
            TypeReference? referenceElement,
            bool hasInitializer
        )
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
}
