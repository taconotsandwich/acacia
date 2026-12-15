using System;
using System.Collections.Generic;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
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
            IReadOnlyList<ForeignStoredField>? foreignStoredFields = null
        )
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
}
