using System;
using System.Collections.Generic;

namespace Acacia.SourceGenerator
{
    internal sealed class SerializableFieldInfo
    {
        public string Name { get; }
        public IReadOnlyList<string> MemberPath { get; private set; }
        public string TypeName { get; }
        public string Category { get; }
        public string? ElementTypeName { get; }
        public string? ElementCategory { get; }
        public string? KeyTypeName { get; }
        public string? KeyCategory { get; }
        public string? ValueTypeName { get; }
        public string? ValueCategory { get; }
        public string? EnumUnderlyingType { get; }

        /// <summary>For enum elements in arrays/lists/dicts, the underlying type of the enum.</summary>
        public string? ElementEnumUnderlyingType { get; }
        public string? KeyEnumUnderlyingType { get; }
        public string? ValueEnumUnderlyingType { get; }
        public IReadOnlyList<EnumMemberInfo> EnumVariants { get; }
        public IReadOnlyList<EnumMemberInfo> ElementEnumVariants { get; }
        public IReadOnlyList<EnumMemberInfo> KeyEnumVariants { get; }
        public IReadOnlyList<EnumMemberInfo> ValueEnumVariants { get; }

        /// <summary>
        /// For [Serializable] types, the recursively classified sub-fields.
        /// Null for non-serializable categories.
        /// </summary>
        public List<SerializableFieldInfo>? SubFields { get; }

        /// <summary>For collections with [Serializable] element types, the element's sub-fields.</summary>
        public List<SerializableFieldInfo>? ElementSubFields { get; }

        /// <summary>For dictionaries with [Serializable] key types, the key's sub-fields.</summary>
        public List<SerializableFieldInfo>? KeySubFields { get; }

        /// <summary>For dictionaries with [Serializable] value types, the value's sub-fields.</summary>
        public List<SerializableFieldInfo>? ValueSubFields { get; }

        /// <summary>Property attributes (Range, Tooltip, etc.) collected from the field declaration.</summary>
        public List<FieldAttributeData> Attributes { get; }
        public string? AssetTypeName { get; }
        public string? AssetTypeDisplayName { get; }
        public string? ComponentTypeDescriptorKey { get; }
        public string? ElementComponentTypeDescriptorKey { get; }
        public string? ValueComponentTypeDescriptorKey { get; }
        public bool HasInitializer { get; private set; }
        public string? DefaultValueJson { get; private set; }
        public string? DescriptorDefaultValueJson { get; private set; }
        public bool IsNativeBacked { get; private set; }
        public ReferenceContractInfo? ReferenceContract { get; }
        public bool Replicated { get; private set; }
        public bool Predict { get; private set; }
        public bool Interpolate { get; private set; }

        /// <summary>The keys <see cref="Name"/> was stored under before, from <c>[FormerlyNamed]</c>.</summary>
        public IReadOnlyList<string> FormerNames { get; private set; } = Array.Empty<string>();

        public SerializableFieldInfo(
            string name,
            string typeName,
            string category,
            string? elementTypeName = null,
            string? elementCategory = null,
            string? keyTypeName = null,
            string? keyCategory = null,
            string? valueTypeName = null,
            string? valueCategory = null,
            string? enumUnderlyingType = null,
            string? elementEnumUnderlyingType = null,
            string? keyEnumUnderlyingType = null,
            string? valueEnumUnderlyingType = null,
            List<EnumMemberInfo>? enumVariants = null,
            List<EnumMemberInfo>? elementEnumVariants = null,
            List<EnumMemberInfo>? keyEnumVariants = null,
            List<EnumMemberInfo>? valueEnumVariants = null,
            List<SerializableFieldInfo>? subFields = null,
            List<SerializableFieldInfo>? elementSubFields = null,
            List<SerializableFieldInfo>? keySubFields = null,
            List<SerializableFieldInfo>? valueSubFields = null,
            List<FieldAttributeData>? attributes = null,
            string? assetTypeName = null,
            string? assetTypeDisplayName = null,
            string? componentTypeDescriptorKey = null,
            string? elementComponentTypeDescriptorKey = null,
            string? valueComponentTypeDescriptorKey = null,
            IReadOnlyList<string>? memberPath = null,
            ReferenceContractInfo? referenceContract = null
        )
        {
            Name = name;
            MemberPath = memberPath ?? new[] { name };
            TypeName = typeName;
            Category = category;
            ElementTypeName = elementTypeName;
            ElementCategory = elementCategory;
            KeyTypeName = keyTypeName;
            KeyCategory = keyCategory;
            ValueTypeName = valueTypeName;
            ValueCategory = valueCategory;
            EnumUnderlyingType = enumUnderlyingType;
            ElementEnumUnderlyingType = elementEnumUnderlyingType;
            KeyEnumUnderlyingType = keyEnumUnderlyingType;
            ValueEnumUnderlyingType = valueEnumUnderlyingType;
            EnumVariants = enumVariants ?? new List<EnumMemberInfo>();
            ElementEnumVariants = elementEnumVariants ?? new List<EnumMemberInfo>();
            KeyEnumVariants = keyEnumVariants ?? new List<EnumMemberInfo>();
            ValueEnumVariants = valueEnumVariants ?? new List<EnumMemberInfo>();
            SubFields = subFields;
            ElementSubFields = elementSubFields;
            KeySubFields = keySubFields;
            ValueSubFields = valueSubFields;
            Attributes = attributes ?? new List<FieldAttributeData>();
            AssetTypeName = assetTypeName;
            AssetTypeDisplayName = assetTypeDisplayName;
            ComponentTypeDescriptorKey = componentTypeDescriptorKey;
            ElementComponentTypeDescriptorKey = elementComponentTypeDescriptorKey;
            ValueComponentTypeDescriptorKey = valueComponentTypeDescriptorKey;
            ReferenceContract = referenceContract;
        }

        public void SetDefaultValue(bool hasInitializer, string defaultValueJson, string? descriptorDefaultValueJson)
        {
            HasInitializer = hasInitializer;
            DefaultValueJson = defaultValueJson;
            DescriptorDefaultValueJson = descriptorDefaultValueJson;
        }

        public void SetNativeBacked(bool isNativeBacked)
        {
            IsNativeBacked = isNativeBacked;
        }

        public void SetMemberPath(IReadOnlyList<string> memberPath)
        {
            MemberPath = memberPath;
        }

        public void SetFormerNames(IReadOnlyList<string> formerNames)
        {
            FormerNames = formerNames;
        }

        public void SetReplicationPolicy(bool predict, bool interpolate)
        {
            Replicated = true;
            Predict = predict;
            Interpolate = interpolate;
        }
    }
}
