using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private static BehaviourInfo? GetBehaviourInfo(GeneratorSyntaxContext ctx)
        {
            ClassDeclarationSyntax classDecl = (ClassDeclarationSyntax)ctx.Node;

            if (ctx.SemanticModel.GetDeclaredSymbol(classDecl) is not INamedTypeSymbol symbol)
            {
                return null;
            }

            if (symbol.IsAbstract)
            {
                return null;
            }

            if (!InheritsFrom(symbol, BehaviourName))
            {
                return null;
            }

            if (IsUnsupportedScriptShape(symbol))
            {
                return null;
            }

            string codeQualifiedName = symbol.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            string fullyQualifiedName = codeQualifiedName.Replace("global::", string.Empty);
            string dimension = GetScriptDimension(symbol);

            byte[] nameBytes = Encoding.UTF8.GetBytes(fullyQualifiedName);
            ulong typeId = XxHash64.Hash(nameBytes);

            ushort callbackMask = ComputeCallbackMask(symbol);

            int executionOrder = 0;
            List<ulong> requiredComponentTypeIds = new List<ulong>();
            List<string> requiredComponentNames = new List<string>();

            foreach (var attr in symbol.GetAttributes())
            {
                if (IsExactEngineType(attr.AttributeClass, "ExecutionOrderAttribute") &&
                    attr.ConstructorArguments.Length == 1 &&
                    attr.ConstructorArguments[0].Value is int order)
                {
                    executionOrder = order;
                }
                else if (IsExactEngineType(attr.AttributeClass, "RequireComponentAttribute") &&
                    attr.ConstructorArguments.Length == 1 &&
                    attr.ConstructorArguments[0].Value is INamedTypeSymbol reqType)
                {
                    string reqFqn = reqType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)
                        .Replace("global::", string.Empty);
                    byte[] reqBytes = Encoding.UTF8.GetBytes(reqFqn);
                    ulong reqTypeId = XxHash64.Hash(reqBytes);
                    requiredComponentTypeIds.Add(reqTypeId);
                    requiredComponentNames.Add(reqType.Name);
                }
            }

            Compilation compilation = ctx.SemanticModel.Compilation;
            var referenceBuilder = new ReferenceModelBuilder(compilation);
            List<FixedNativeFieldInfo> fixedNativeFields = CollectFixedNativeFields(
                symbol,
                compilation,
                referenceBuilder);
            List<SerializableFieldInfo> dynamicFields = CollectDynamicFields(
                symbol,
                compilation,
                referenceBuilder);
            List<SerializableFieldInfo> serializableFields = CollectSerializableFields(
                symbol,
                compilation,
                referenceBuilder);
            List<AggregateFieldInfo> aggregateFields = CollectAggregateFields(symbol, referenceBuilder);
            IReadOnlyList<ReplicatedFieldViolation> replicationViolations =
                ApplyReplicationPolicies(symbol, fixedNativeFields, dynamicFields);

            IReadOnlyList<ReferenceTypeInfo> referenceTypes = referenceBuilder.ReferenceTypes;
            var classAttributeViolations = new List<ClassAttributeViolation>();
            ScriptPresentationInfo presentation = ReadPresentation(symbol, classAttributeViolations);

            bool isPartial = classDecl.Modifiers.Any(SyntaxKind.PartialKeyword);
            return new BehaviourInfo(fullyQualifiedName, codeQualifiedName, AccessibilityKeyword(symbol.DeclaredAccessibility), typeId, callbackMask, executionOrder, dimension, fixedNativeFields, dynamicFields, serializableFields, aggregateFields, isPartial, classDecl.Identifier.GetLocation(), requiredComponentTypeIds, requiredComponentNames, referenceTypes, referenceBuilder.Violations, replicationViolations, presentation, classAttributeViolations);
        }

        private static IReadOnlyList<ReplicatedFieldViolation> ApplyReplicationPolicies(
            INamedTypeSymbol symbol,
            IReadOnlyList<FixedNativeFieldInfo> fixedFields,
            IReadOnlyList<SerializableFieldInfo> dynamicFields)
        {
            var violations = new List<ReplicatedFieldViolation>();
            var seenNames = new HashSet<string>(StringComparer.Ordinal);
            foreach (INamedTypeSymbol current in SerializableOwnerHierarchy(symbol, baseFirst: false))
            {
                foreach (ISymbol member in current.GetMembers())
                {
                    if (member is not IFieldSymbol field)
                        continue;

                    if (field.IsStatic || field.IsConst)
                    {
                        if (TryGetReplicationPolicy(field, out _, out _))
                        {
                            violations.Add(new ReplicatedFieldViolation(
                                field.Name,
                                "static and const fields are not woven",
                                field.Locations.FirstOrDefault() ?? Location.None));
                        }
                        continue;
                    }
                    if (!seenNames.Add(field.Name))
                        continue;
                    if (!TryGetReplicationPolicy(field, out bool predict, out bool interpolate))
                        continue;

                    Location location = field.Locations.FirstOrDefault() ?? Location.None;
                    if (HasAttribute(field, "NonSerializedAttribute"))
                    {
                        violations.Add(new ReplicatedFieldViolation(
                            field.Name,
                            "[NonSerialized] excludes the field from ECS storage",
                            location));
                        continue;
                    }

                    FixedNativeFieldInfo[] matchingFixed = fixedFields
                        .Where(candidate => candidate.MemberPath.Count > 0 &&
                            string.Equals(candidate.MemberPath[0], field.Name, StringComparison.Ordinal))
                        .ToArray();
                    SerializableFieldInfo[] matchingDynamic = dynamicFields
                        .Where(candidate => candidate.MemberPath.Count > 0 &&
                            string.Equals(candidate.MemberPath[0], field.Name, StringComparison.Ordinal))
                        .ToArray();
                    if (matchingFixed.Length == 0 && matchingDynamic.Length == 0)
                    {
                        bool serialized = field.DeclaredAccessibility == Accessibility.Public ||
                            HasAttribute(field, "SerializeFieldAttribute");
                        violations.Add(new ReplicatedFieldViolation(
                            field.Name,
                            serialized
                                ? "the field type is unsupported or cannot be woven"
                                : "the field is not public and is missing [SerializeField]",
                            location));
                        continue;
                    }

                    if (interpolate && (matchingDynamic.Length != 0 || matchingFixed.Any(
                        candidate => GetEcsFixedFieldManifest(candidate.TypeName).TypeTag is not (0 or 3 or >= 8 and <= 11))))
                    {
                        violations.Add(new ReplicatedFieldViolation(
                            field.Name, "interpolation requires fixed float, vector, or quaternion fields", location));
                        continue;
                    }
                    foreach (FixedNativeFieldInfo candidate in matchingFixed)
                        candidate.SetReplicationPolicy(predict, interpolate);
                    foreach (SerializableFieldInfo candidate in matchingDynamic)
                        candidate.SetReplicationPolicy(predict, interpolate);
                }
            }
            return violations;
        }

        private static bool TryGetReplicationPolicy(IFieldSymbol field, out bool predict, out bool interpolate)
        {
            predict = false;
            interpolate = false;
            foreach (AttributeData attribute in field.GetAttributes())
            {
                INamedTypeSymbol? attributeType = attribute.AttributeClass;
                if (attributeType == null ||
                    attributeType.Name != "ReplicatedAttribute" ||
                    attributeType.ContainingNamespace?.ToDisplayString() != "Acacia.Engine" ||
                    attributeType.ContainingAssembly?.Name != "Acacia.Engine")
                    continue;
                if (attribute.ConstructorArguments.Length >= 1 &&
                    attribute.ConstructorArguments[0].Value is bool constructorPredict)
                {
                    predict = constructorPredict;
                }
                if (attribute.ConstructorArguments.Length >= 2 &&
                    attribute.ConstructorArguments[1].Value is bool constructorInterpolate)
                    interpolate = constructorInterpolate;
                foreach (KeyValuePair<string, TypedConstant> argument in attribute.NamedArguments)
                {
                    if (string.Equals(argument.Key, "Predict", StringComparison.Ordinal) &&
                        argument.Value.Value is bool namedPredict)
                    {
                        predict = namedPredict;
                    }
                    if (string.Equals(argument.Key, "Interpolate", StringComparison.Ordinal) &&
                        argument.Value.Value is bool namedInterpolate)
                        interpolate = namedInterpolate;
                }
                return true;
            }
            return false;
        }

        /// <summary>
        /// Unified field discovery. Collects fields stored in the fixed native blob:
        /// - Public instance fields (not static, not const) -> ECS-backed unless [NonSerialized]
        /// - [SerializeField] private/internal fields -> ECS-backed unless [NonSerialized]
        /// - [NonSerialized] fields -> excluded from everything
        /// - Fixed-size unmanaged types are stored in the script field blob.
        /// - Dynamic types are collected separately for DynamicScriptFields.
        /// </summary>
        private const int MaxAggregateDepth = 16;

        private static bool IsSerializableAggregateType(ITypeSymbol type)
        {
            return (type.TypeKind == TypeKind.Class || type.TypeKind == TypeKind.Struct) &&
                HasSerializableAttribute(type);
        }

        private static bool TryAnalyzeAggregateType(
            INamedTypeSymbol type,
            bool collectionRole,
            string rootPath,
            out List<AggregateLeafInfo> leaves,
            out string error,
            ReferenceModelBuilder? referenceBuilder = null)
        {
            leaves = new List<AggregateLeafInfo>();
            var active = new HashSet<INamedTypeSymbol>(SymbolEqualityComparer.Default);
            var path = new List<string>();
            return TryAnalyzeAggregateTypeRecursive(
                type,
                collectionRole,
                rootPath,
                path,
                active,
                0,
                leaves,
                out error,
                referenceBuilder);
        }

        private static bool TryAnalyzeAggregateTypeRecursive(
            INamedTypeSymbol type,
            bool collectionRole,
            string rootPath,
            List<string> path,
            HashSet<INamedTypeSymbol> active,
            int depth,
            List<AggregateLeafInfo> leaves,
            out string error,
            ReferenceModelBuilder? referenceBuilder)
        {
            string currentPath = path.Count == 0
                ? rootPath
                : rootPath + "." + string.Join(".", path);
            string displayType = type.ToDisplayString(ClrTypeFormat).Replace("global::", string.Empty);

            if (depth >= MaxAggregateDepth)
            {
                error = $"aggregate path '{currentPath}' of type '{displayType}' exceeds the maximum nesting depth of {MaxAggregateDepth}";
                return false;
            }

            if (!active.Add(type))
            {
                error = $"aggregate path '{currentPath}' contains a cycle through type '{displayType}'";
                return false;
            }

            if (collectionRole && type.TypeKind != TypeKind.Struct)
            {
                error = $"aggregate collection role '{currentPath}' uses class type '{displayType}'; only [Serializable] structs are supported";
                active.Remove(type);
                return false;
            }

            if (!TryValidateAggregateHierarchy(type, currentPath, out error))
            {
                active.Remove(type);
                return false;
            }

            if (type.TypeKind == TypeKind.Class)
            {
                if (type.IsAbstract)
                {
                    error = $"aggregate path '{currentPath}' uses abstract class '{displayType}'";
                    active.Remove(type);
                    return false;
                }
            }

            int leafCountBeforeType = leaves.Count;
            foreach (IFieldSymbol field in GetSerializableAggregateFields(type))
            {
                path.Add(field.Name);
                string fieldPath = rootPath + "." + string.Join(".", path);
                ReferenceContractInfo? referenceContract =
                    referenceBuilder?.AnalyzeField(field);
                if (HasReferenceAttribute(field) && referenceContract == null)
                {
                    error = $"aggregate path '{fieldPath}' has an invalid [Reference] contract";
                    path.RemoveAt(path.Count - 1);
                    active.Remove(type);
                    return false;
                }

                if (referenceContract == null &&
                    IsSerializableAggregateType(field.Type) &&
                    field.Type is INamedTypeSymbol nestedAggregate)
                {
                    if (!TryAnalyzeAggregateTypeRecursive(
                        nestedAggregate,
                        collectionRole,
                        rootPath,
                        path,
                        active,
                        depth + 1,
                        leaves,
                        out error,
                        referenceBuilder))
                    {
                        path.RemoveAt(path.Count - 1);
                        active.Remove(type);
                        return false;
                    }
                    path.RemoveAt(path.Count - 1);
                    continue;
                }

                string codeTypeName = field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string fullTypeName = field.Type.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);
                SerializableFieldInfo? info = ClassifySerializableField(
                    field.Name,
                    codeTypeName,
                    fullTypeName,
                    field.Type,
                    depth + 1,
                    useAccessor: false,
                    referenceContract: referenceContract,
                    referenceBuilder: referenceBuilder);

                bool isFixedLeaf = IsFixedNativeField(field) ||
                    (referenceContract != null && IsDirectReferenceFieldType(field.Type));
                bool isDynamicLeaf = info != null && IsNativeBackedDynamicField(info);
                if (collectionRole)
                {
                    if (info != null &&
                        (info.Category == "array" || info.Category == "list" ||
                            info.Category == "dictionary" || info.Category == "hashSet"))
                    {
                        error = $"aggregate collection layout '{fieldPath}' contains nested collection type '{fullTypeName}'";
                        path.RemoveAt(path.Count - 1);
                        active.Remove(type);
                        return false;
                    }

                    if (!IsAggregateLayoutLeaf(info, field))
                    {
                        error = $"aggregate collection layout '{fieldPath}' has unsupported leaf type '{fullTypeName}'";
                        path.RemoveAt(path.Count - 1);
                        active.Remove(type);
                        return false;
                    }
                }
                else if (!isFixedLeaf && !isDynamicLeaf)
                {
                    error = $"aggregate path '{fieldPath}' has unsupported ECS leaf type '{fullTypeName}'";
                    path.RemoveAt(path.Count - 1);
                    active.Remove(type);
                    return false;
                }

                if (info == null)
                {
                    error = $"aggregate path '{fieldPath}' has unsupported serialized leaf type '{fullTypeName}'";
                    path.RemoveAt(path.Count - 1);
                    active.Remove(type);
                    return false;
                }

                leaves.Add(new AggregateLeafInfo(path.ToArray(), field, info));
                path.RemoveAt(path.Count - 1);
            }

            if (leaves.Count == leafCountBeforeType)
            {
                error = $"aggregate path '{currentPath}' of type '{displayType}' contains no serialized leaves";
                active.Remove(type);
                return false;
            }

            active.Remove(type);
            error = string.Empty;
            return true;
        }

        private static bool TryValidateAggregateHierarchy(
            INamedTypeSymbol type,
            string currentPath,
            out string error)
        {
            List<INamedTypeSymbol> hierarchy = GetAggregateHierarchy(type);
            var serializedFields = new Dictionary<string, IFieldSymbol>(StringComparer.Ordinal);
            foreach (INamedTypeSymbol hierarchyType in hierarchy)
            {
                string hierarchyTypeName = hierarchyType.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);
                if (!HasSerializableAttribute(hierarchyType))
                {
                    error = $"aggregate path '{currentPath}' uses type '{type.ToDisplayString(ClrTypeFormat).Replace("global::", string.Empty)}' with non-[Serializable] base type '{hierarchyTypeName}'";
                    return false;
                }

                if (hierarchyType.TypeKind == TypeKind.Class)
                {
                    bool hasParameterlessConstructor = hierarchyType.InstanceConstructors.Any(
                        constructor => constructor.Parameters.Length == 0);
                    if (!hasParameterlessConstructor)
                    {
                        error = $"aggregate path '{currentPath}' uses class '{hierarchyTypeName}' without a parameterless constructor";
                        return false;
                    }
                }

                if (HasNonTrivialParameterlessConstructor(hierarchyType))
                {
                    error = $"aggregate path '{currentPath}' uses type '{hierarchyTypeName}' whose parameterless constructor contains executable code";
                    return false;
                }

                foreach (IFieldSymbol field in hierarchyType.GetMembers().OfType<IFieldSymbol>())
                {
                    if (!IsSerializableAggregateField(field))
                        continue;
                    if (serializedFields.TryGetValue(field.Name, out IFieldSymbol? hiddenField))
                    {
                        string hiddenTypeName = hiddenField.ContainingType.ToDisplayString(ClrTypeFormat)
                            .Replace("global::", string.Empty);
                        error = $"aggregate path '{currentPath}.{field.Name}' has hidden duplicate serialized field name '{field.Name}' across aggregate types '{hiddenTypeName}' and '{hierarchyTypeName}'";
                        return false;
                    }
                    serializedFields.Add(field.Name, field);
                }
            }

            error = string.Empty;
            return true;
        }

        private static List<INamedTypeSymbol> GetAggregateHierarchy(INamedTypeSymbol type)
        {
            var hierarchy = new List<INamedTypeSymbol>();
            INamedTypeSymbol? current = type;
            while (current != null && !IsAggregateHierarchyTerminator(current))
            {
                hierarchy.Add(current);
                current = current.BaseType;
            }
            hierarchy.Reverse();
            return hierarchy;
        }

        private static bool IsAggregateHierarchyTerminator(INamedTypeSymbol type)
        {
            if (type.SpecialType == SpecialType.System_Object)
                return true;
            return type.ToDisplayString(ClrTypeFormat).Replace("global::", string.Empty) ==
                "System.ValueType";
        }

        private static bool HasNonTrivialParameterlessConstructor(INamedTypeSymbol type)
        {
            IMethodSymbol? constructor = type.InstanceConstructors.FirstOrDefault(
                candidate => candidate.Parameters.Length == 0);
            if (constructor == null || constructor.IsImplicitlyDeclared)
                return false;
            if (constructor.DeclaringSyntaxReferences.Length == 0)
                return true;

            foreach (SyntaxReference syntaxReference in constructor.DeclaringSyntaxReferences)
            {
                if (syntaxReference.GetSyntax() is not ConstructorDeclarationSyntax declaration)
                    return true;
                if (declaration.Initializer != null ||
                    declaration.ExpressionBody != null ||
                    (declaration.Body != null && declaration.Body.Statements.Count > 0))
                {
                    return true;
                }
            }
            return false;
        }

        private static IEnumerable<IFieldSymbol> GetSerializableAggregateFields(INamedTypeSymbol type)
        {
            var hierarchy = new Stack<INamedTypeSymbol>();
            INamedTypeSymbol? current = type;
            while (current != null && !IsAggregateHierarchyTerminator(current))
            {
                hierarchy.Push(current);
                current = current.BaseType;
            }

            var seenNames = new HashSet<string>();
            while (hierarchy.Count > 0)
            {
                INamedTypeSymbol declaringType = hierarchy.Pop();
                foreach (IFieldSymbol field in declaringType.GetMembers().OfType<IFieldSymbol>())
                {
                    if (!IsSerializableAggregateField(field))
                        continue;
                    if (seenNames.Add(field.Name))
                        yield return field;
                }
            }
        }

        private static bool IsSerializableAggregateField(IFieldSymbol field)
        {
            if (field.IsStatic || field.IsConst || field.IsReadOnly ||
                HasAttribute(field, "NonSerializedAttribute"))
            {
                return false;
            }
            return field.DeclaredAccessibility == Accessibility.Public ||
                HasAttribute(field, "SerializeFieldAttribute");
        }

        private static bool IsAggregateLayoutLeaf(SerializableFieldInfo? info, IFieldSymbol field)
        {
            if (info == null)
                return false;
            if (info.ReferenceContract != null)
                return true;
            if (IsFixedNativeField(field))
                return true;
            return info.Category == "string";
        }

    }
}
