using System;
using System.Collections.Generic;

namespace Acacia.SourceGenerator
{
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
            string? referenceTypeName = null
        )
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
}
