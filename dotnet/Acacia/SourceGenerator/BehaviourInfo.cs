using System;
using System.Collections.Generic;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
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

        public BehaviourInfo(
            string fullyQualifiedName,
            string codeQualifiedName,
            string accessibilityKeyword,
            ulong typeId,
            ushort callbackMask,
            int executionOrder,
            string dimension,
            List<FixedNativeFieldInfo> fixedNativeFields,
            List<SerializableFieldInfo> dynamicFields,
            List<SerializableFieldInfo> serializableFields,
            List<AggregateFieldInfo> aggregateFields,
            bool isPartial,
            Location? location = null,
            List<RequiredComponentInfo>? requiredComponents = null,
            IReadOnlyList<ReferenceTypeInfo>? referenceTypes = null,
            IReadOnlyList<ReferenceViolation>? referenceViolations = null,
            IReadOnlyList<ReplicatedFieldViolation>? replicationViolations = null,
            ScriptPresentationInfo? presentation = null,
            IReadOnlyList<ClassAttributeViolation>? classAttributeViolations = null,
            IReadOnlyList<string>? scriptMethods = null,
            IReadOnlyList<string>? formerNames = null
        )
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
}
