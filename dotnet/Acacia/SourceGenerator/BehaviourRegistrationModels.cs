using System;
using System.Collections.Generic;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal sealed class EnumMemberInfo
    {
        public string Name { get; }

        /// <summary>The member's constant as a JSON value, for the descriptor manifest.</summary>
        public string ValueJson { get; }

        public EnumMemberInfo(string name, string valueJson)
        {
            Name = name;
            ValueJson = valueJson;
        }
    }

    internal sealed class FixedNativeFieldInfo
    {
        public string Name { get; }
        public IReadOnlyList<string> MemberPath { get; }
        /// <summary>The blob struct field type name (e.g., "float", "int", "bool").</summary>
        public string TypeName { get; }
        /// <summary>
        /// For enum fields, the code-qualified enum type name used for casting
        /// (e.g., "global::MyGame.MyEnum"). Null for non-enum fields.
        /// </summary>
        public string? EnumTypeName { get; }
        public string? AssetRefTypeName { get; }
        /// <summary>
        /// For a <c>componentRef</c> fixed field, the code-qualified component type
        /// used in the <c>node.TryGet&lt;T&gt;</c> resolve on read. Null otherwise.
        /// </summary>
        public string? RefComponentTypeName { get; }
        public string? ReferenceTypeName { get; }
        /// <summary>Whether this field is an enum type.</summary>
        public bool IsEnum { get; }
        public bool HasInitializer { get; }
        public string DefaultValueJson { get; }
        public ReferenceContractInfo? ReferenceContract { get; }
        public bool Replicated { get; private set; }
        public bool Predict { get; private set; }
        public bool Interpolate { get; private set; }
        /// <summary>The keys <see cref="Name"/> was stored under before, from <c>[FormerlyNamed]</c>.</summary>
        public IReadOnlyList<string> FormerNames { get; private set; } = Array.Empty<string>();

        public FixedNativeFieldInfo(
            string name,
            string typeName,
            string? enumTypeName = null,
            string? assetRefTypeName = null,
            string? refComponentTypeName = null,
            bool isEnum = false,
            bool hasInitializer = false,
            string defaultValueJson = "null",
            IReadOnlyList<string>? memberPath = null,
            ReferenceContractInfo? referenceContract = null,
            string? referenceTypeName = null)
        {
            Name = name;
            MemberPath = memberPath ?? new[] { name };
            TypeName = typeName;
            EnumTypeName = enumTypeName;
            AssetRefTypeName = assetRefTypeName;
            RefComponentTypeName = refComponentTypeName;
            IsEnum = isEnum;
            HasInitializer = hasInitializer;
            DefaultValueJson = defaultValueJson;
            ReferenceContract = referenceContract;
            ReferenceTypeName = referenceTypeName;
        }

        public void SetReplicationPolicy(bool predict, bool interpolate)
        {
            Replicated = true;
            Predict = predict;
            Interpolate = interpolate;
        }

        public void SetFormerNames(IReadOnlyList<string> formerNames)
        {
            FormerNames = formerNames;
        }
    }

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

        public SerializableFieldInfo(string name, string typeName, string category,
            string? elementTypeName = null, string? elementCategory = null,
            string? keyTypeName = null, string? keyCategory = null,
            string? valueTypeName = null, string? valueCategory = null,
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
            ReferenceContractInfo? referenceContract = null)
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

        public void SetDefaultValue(
            bool hasInitializer,
            string defaultValueJson,
            string? descriptorDefaultValueJson)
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

    internal sealed class AggregateFieldInfo
    {
        public string Name { get; }
        public IReadOnlyList<string> MemberPath { get; }
        public string TypeName { get; }
        public bool IsValueType { get; }

        public AggregateFieldInfo(
            string name,
            IReadOnlyList<string> memberPath,
            string typeName,
            bool isValueType)
        {
            Name = name;
            MemberPath = memberPath;
            TypeName = typeName;
            IsValueType = isValueType;
        }
    }

    internal sealed class BehaviourInfo
    {
        public string FullyQualifiedName { get; }
        public string CodeQualifiedName { get; }
        public string AccessibilityKeyword { get; }
        public ulong TypeId { get; }
        public ushort CallbackMask { get; }
        public int ExecutionOrder { get; }
        public string Dimension { get; }
        public List<FixedNativeFieldInfo> FixedNativeFields { get; }
        public List<SerializableFieldInfo> DynamicFields { get; }
        public List<SerializableFieldInfo> SerializableFields { get; }
        public List<AggregateFieldInfo> AggregateFields { get; }
        public Location? Location { get; }
        public List<RequiredComponentInfo> RequiredComponents { get; }
        public bool IsPartial { get; }
        public IReadOnlyList<ReferenceTypeInfo> ReferenceTypes { get; }
        public IReadOnlyList<ReferenceViolation> ReferenceViolations { get; }
        public IReadOnlyList<ReplicatedFieldViolation> ReplicationViolations { get; }
        public ScriptPresentationInfo Presentation { get; }
        public IReadOnlyList<ClassAttributeViolation> ClassAttributeViolations { get; }
        /// <summary>The methods a timeline method-call clip may fire, by name.</summary>
        public IReadOnlyList<string> ScriptMethods { get; }

        /// <summary>The old full names <c>[FormerlyNamed]</c> gives the script, which scenes may still store.</summary>
        public IReadOnlyList<string> FormerNames { get; }

        public BehaviourInfo(string fullyQualifiedName, string codeQualifiedName, string accessibilityKeyword, ulong typeId, ushort callbackMask, int executionOrder, string dimension, List<FixedNativeFieldInfo> fixedNativeFields, List<SerializableFieldInfo> dynamicFields, List<SerializableFieldInfo> serializableFields, List<AggregateFieldInfo> aggregateFields, bool isPartial, Location? location = null, List<RequiredComponentInfo>? requiredComponents = null, IReadOnlyList<ReferenceTypeInfo>? referenceTypes = null, IReadOnlyList<ReferenceViolation>? referenceViolations = null, IReadOnlyList<ReplicatedFieldViolation>? replicationViolations = null, ScriptPresentationInfo? presentation = null, IReadOnlyList<ClassAttributeViolation>? classAttributeViolations = null, IReadOnlyList<string>? scriptMethods = null, IReadOnlyList<string>? formerNames = null)
        {
            FullyQualifiedName = fullyQualifiedName;
            CodeQualifiedName = codeQualifiedName;
            AccessibilityKeyword = accessibilityKeyword;
            TypeId = typeId;
            CallbackMask = callbackMask;
            ExecutionOrder = executionOrder;
            Dimension = dimension;
            FixedNativeFields = fixedNativeFields;
            DynamicFields = dynamicFields;
            SerializableFields = serializableFields;
            AggregateFields = aggregateFields;
            Location = location;
            RequiredComponents = requiredComponents ?? new List<RequiredComponentInfo>();
            IsPartial = isPartial;
            ReferenceTypes = referenceTypes ?? Array.Empty<ReferenceTypeInfo>();
            ReferenceViolations = referenceViolations ?? Array.Empty<ReferenceViolation>();
            ReplicationViolations = replicationViolations ?? Array.Empty<ReplicatedFieldViolation>();
            Presentation = presentation ?? ScriptPresentationInfo.Default;
            ClassAttributeViolations = classAttributeViolations ?? Array.Empty<ClassAttributeViolation>();
            ScriptMethods = scriptMethods ?? Array.Empty<string>();
            FormerNames = formerNames ?? Array.Empty<string>();
        }
    }

    /// <summary>
    /// What a script's class attributes say about how the editor presents it:
    /// its Add Component menu path and order, whether it is left out of the
    /// menu, its documentation page, its icon and whether it is a selection
    /// base.
    /// </summary>
    internal sealed class ScriptPresentationInfo
    {
        public static readonly ScriptPresentationInfo Default =
            new ScriptPresentationInfo(null, 0, false, null, Acacia.Tooling.EditorIcons.Script, false);

        /// <summary>The <c>[AddComponentMenu]</c> path, or null for none.</summary>
        public string? MenuPath { get; }
        public int MenuOrder { get; }
        public bool HideInMenu { get; }
        /// <summary>The <c>[HelpURL]</c> page, or null for none.</summary>
        public string? HelpUrl { get; }
        /// <summary>The editor icon name or project asset path.</summary>
        public string? Icon { get; }
        /// <summary>
        /// <c>[SelectionBase]</c>: a viewport click under the script's node
        /// selects that node first.
        /// </summary>
        public bool SelectionBase { get; }

        public ScriptPresentationInfo(
            string? menuPath,
            int menuOrder,
            bool hideInMenu,
            string? helpUrl,
            string? icon,
            bool selectionBase)
        {
            MenuPath = menuPath;
            MenuOrder = menuOrder;
            HideInMenu = hideInMenu;
            HelpUrl = helpUrl;
            Icon = icon;
            SelectionBase = selectionBase;
        }
    }

    /// <summary>A class attribute whose arguments the script cannot carry.</summary>
    /// <summary>
    /// One <c>[RequireComponent]</c> of a script: the descriptor key of what it
    /// names and, when that is a script, its type id.
    /// </summary>
    internal sealed class RequiredComponentInfo
    {
        public string DescriptorKey { get; }
        public ulong? ScriptTypeId { get; }

        public RequiredComponentInfo(string descriptorKey, ulong? scriptTypeId)
        {
            DescriptorKey = descriptorKey;
            ScriptTypeId = scriptTypeId;
        }
    }

    internal sealed class ClassAttributeViolation
    {
        public string Reason { get; }
        public Location? Location { get; }

        public ClassAttributeViolation(string reason, Location? location)
        {
            Reason = reason;
            Location = location;
        }
    }

    internal sealed class ReplicatedFieldViolation
    {
        public string FieldName { get; }
        public string Reason { get; }
        public Location Location { get; }

        public ReplicatedFieldViolation(string fieldName, string reason, Location location)
        {
            FieldName = fieldName;
            Reason = reason;
            Location = location;
        }
    }

    internal sealed class ReferenceContractInfo
    {
        public string DeclaredType { get; }
        public IReadOnlyList<ReferenceImplementerInfo> Implementers { get; }

        public ReferenceContractInfo(
            string declaredType,
            IReadOnlyList<ReferenceImplementerInfo> implementers)
        {
            DeclaredType = declaredType;
            Implementers = implementers;
        }
    }

    internal sealed class ReferenceImplementerInfo
    {
        public string FullyQualifiedName { get; }
        public ulong TypeId { get; }

        public ReferenceImplementerInfo(string fullyQualifiedName, ulong typeId)
        {
            FullyQualifiedName = fullyQualifiedName;
            TypeId = typeId;
        }
    }

    internal sealed class ReferenceTypeInfo
    {
        public string FullyQualifiedName { get; }
        public string CodeQualifiedName { get; }
        public ulong TypeId { get; }
        public List<FixedNativeFieldInfo> FixedNativeFields { get; }
        public List<SerializableFieldInfo> DynamicFields { get; }
        public List<AggregateFieldInfo> AggregateFields { get; }
        public bool FactoryEligible { get; }
        public Location Location { get; }

        /// <summary>
        /// The name of the referenced assembly that declares the type, or null when the
        /// compilation declares it. A foreign type stores only its public fields.
        /// </summary>
        public string? ForeignAssembly { get; }

        /// <summary>
        /// For a type from another assembly, the public fields its generated storage class
        /// declares and copies; empty for a type the compilation declares.
        /// </summary>
        public IReadOnlyList<ForeignStoredField> ForeignStoredFields { get; }

        public ReferenceTypeInfo(
            string fullyQualifiedName,
            string codeQualifiedName,
            ulong typeId,
            List<FixedNativeFieldInfo> fixedNativeFields,
            List<SerializableFieldInfo> dynamicFields,
            List<AggregateFieldInfo> aggregateFields,
            Location location,
            string? foreignAssembly = null,
            IReadOnlyList<ForeignStoredField>? foreignStoredFields = null)
        {
            ForeignAssembly = foreignAssembly;
            ForeignStoredFields = foreignStoredFields ?? Array.Empty<ForeignStoredField>();
            FullyQualifiedName = fullyQualifiedName;
            CodeQualifiedName = codeQualifiedName;
            TypeId = typeId;
            FixedNativeFields = fixedNativeFields;
            DynamicFields = dynamicFields;
            AggregateFields = aggregateFields;
            FactoryEligible = true;
            Location = location;
        }
    }

    /// <summary>A public field of a reference type from another assembly, as its storage declares it.</summary>
    internal sealed class ForeignStoredField
    {
        public string Name { get; }
        public string CodeTypeName { get; }
        public bool IsUnmanaged { get; }

        public ForeignStoredField(string name, string codeTypeName, bool isUnmanaged)
        {
            Name = name;
            CodeTypeName = codeTypeName;
            IsUnmanaged = isUnmanaged;
        }
    }

    internal enum ReferenceViolationKind
    {
        StructImplementation,
        UnsupportedContract,
        InvalidInitializer,
    }

    internal sealed class ReferenceViolation
    {
        public ReferenceViolationKind Kind { get; }
        public string FieldName { get; }
        public string Detail { get; }
        public string? ImplementationName { get; }
        public Location Location { get; }

        public ReferenceViolation(
            ReferenceViolationKind kind,
            string fieldName,
            string detail,
            Location location,
            string? implementationName = null)
        {
            Kind = kind;
            FieldName = fieldName;
            Detail = detail;
            Location = location;
            ImplementationName = implementationName;
        }
    }

    internal sealed class InterfaceViolation : IEquatable<InterfaceViolation>
    {
        public string ClassName { get; }
        public List<InterfaceViolationEntry> Violations { get; }
        public Location Location { get; }

        public InterfaceViolation(string className, List<InterfaceViolationEntry> violations, Location location)
        {
            ClassName = className;
            Violations = violations;
            Location = location;
        }

        public bool Equals(InterfaceViolation? other)
        {
            if (other is null) return false;
            if (ReferenceEquals(this, other)) return true;
            if (ClassName != other.ClassName) return false;
            if (Violations.Count != other.Violations.Count) return false;
            for (int i = 0; i < Violations.Count; i++)
            {
                if (!Violations[i].Equals(other.Violations[i])) return false;
            }
            return true;
        }

        public override bool Equals(object? obj) => Equals(obj as InterfaceViolation);

        public override int GetHashCode()
        {
            int hash = ClassName.GetHashCode();
            foreach (var v in Violations)
            {
                hash = hash * 31 + v.GetHashCode();
            }
            return hash;
        }
    }

    internal sealed class InterfaceViolationEntry : IEquatable<InterfaceViolationEntry>
    {
        public string InterfaceName { get; }
        public string RequiredBase { get; }

        public InterfaceViolationEntry(string interfaceName, string requiredBase)
        {
            InterfaceName = interfaceName;
            RequiredBase = requiredBase;
        }

        public bool Equals(InterfaceViolationEntry? other)
        {
            if (other is null) return false;
            return InterfaceName == other.InterfaceName && RequiredBase == other.RequiredBase;
        }

        public override bool Equals(object? obj) => Equals(obj as InterfaceViolationEntry);

        public override int GetHashCode() => InterfaceName.GetHashCode() ^ RequiredBase.GetHashCode();
    }

    internal sealed class NativeFieldViolation : IEquatable<NativeFieldViolation>
    {
        public string ClassName { get; }
        public List<NativeFieldViolationEntry> Fields { get; }
        public Location Location { get; }

        public NativeFieldViolation(string className, List<NativeFieldViolationEntry> fields, Location location)
        {
            ClassName = className;
            Fields = fields;
            Location = location;
        }

        public bool Equals(NativeFieldViolation? other)
        {
            if (other is null) return false;
            if (ReferenceEquals(this, other)) return true;
            if (ClassName != other.ClassName) return false;
            if (Fields.Count != other.Fields.Count) return false;
            for (int i = 0; i < Fields.Count; i++)
            {
                if (!Fields[i].Equals(other.Fields[i])) return false;
            }
            return true;
        }

        public override bool Equals(object? obj) => Equals(obj as NativeFieldViolation);

        public override int GetHashCode()
        {
            int hash = ClassName.GetHashCode();
            foreach (var f in Fields)
            {
                hash = hash * 31 + f.GetHashCode();
            }
            return hash;
        }
    }

    internal sealed class NativeFieldViolationEntry : IEquatable<NativeFieldViolationEntry>
    {
        public string FieldName { get; }
        public string TypeName { get; }

        public NativeFieldViolationEntry(string fieldName, string typeName)
        {
            FieldName = fieldName;
            TypeName = typeName;
        }

        public bool Equals(NativeFieldViolationEntry? other)
        {
            if (other is null) return false;
            return FieldName == other.FieldName && TypeName == other.TypeName;
        }

        public override bool Equals(object? obj) => Equals(obj as NativeFieldViolationEntry);

        public override int GetHashCode() => FieldName.GetHashCode() ^ TypeName.GetHashCode();
    }

}
