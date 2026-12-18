using System;
using System.Collections.Generic;
using System.Linq;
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

            if (!GeneratorTypes.InheritsFrom(symbol, BehaviourName))
            {
                return null;
            }

            if (IsUnsupportedScriptShape(symbol))
            {
                return null;
            }

            string codeQualifiedName = symbol.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            string fullyQualifiedName = symbol.CanonicalName();
            string dimension = GetScriptDimension(symbol);

            ulong typeId = GeneratorTypes.TypeId(fullyQualifiedName);

            ushort callbackMask = ComputeCallbackMask(symbol);

            int executionOrder = ExecutionOrder(symbol) ?? 0;
            List<RequiredComponentInfo> requiredComponents = ReadRequiredComponents(symbol);

            Compilation compilation = ctx.SemanticModel.Compilation;
            var referenceBuilder = new ReferenceModelBuilder(compilation);
            List<FixedNativeFieldInfo> fixedNativeFields = CollectFixedNativeFields(
                symbol,
                compilation,
                referenceBuilder,
                woven: true
            );
            List<SerializableFieldInfo> dynamicFields = CollectDynamicFields(
                symbol,
                compilation,
                referenceBuilder,
                woven: true
            );
            List<SerializableFieldInfo> serializableFields = CollectSerializableFields(
                symbol,
                compilation,
                referenceBuilder
            );
            List<AggregateFieldInfo> aggregateFields = CollectAggregateFields(
                symbol,
                compilation,
                referenceBuilder,
                woven: true
            );
            IReadOnlyList<ReplicatedFieldViolation> replicationViolations = ApplyReplicationPolicies(
                symbol,
                compilation,
                fixedNativeFields,
                dynamicFields
            );

            IReadOnlyList<ReferenceTypeInfo> referenceTypes = referenceBuilder.ReferenceTypes;
            var classAttributeViolations = new List<ClassAttributeViolation>();
            ScriptPresentationInfo presentation = ReadPresentation(symbol, classAttributeViolations);

            bool isPartial = classDecl.Modifiers.Any(SyntaxKind.PartialKeyword);
            string[] formerNames = GeneratorTypes
                .FormerNames(symbol)
                .Where(name => name != fullyQualifiedName)
                .Distinct(StringComparer.Ordinal)
                .ToArray();
            return new BehaviourInfo(
                fullyQualifiedName,
                codeQualifiedName,
                GeneratorNaming.AccessibilityKeyword(symbol.DeclaredAccessibility),
                typeId,
                callbackMask,
                executionOrder,
                dimension,
                fixedNativeFields,
                dynamicFields,
                serializableFields,
                aggregateFields,
                isPartial,
                classDecl.Identifier.GetLocation(),
                requiredComponents,
                referenceTypes,
                referenceBuilder.Violations,
                replicationViolations,
                presentation,
                classAttributeViolations,
                CollectScriptMethods(symbol, compilation),
                formerNames
            );
        }

        private static IReadOnlyList<ReplicatedFieldViolation> ApplyReplicationPolicies(
            INamedTypeSymbol symbol,
            Compilation compilation,
            IReadOnlyList<FixedNativeFieldInfo> fixedFields,
            IReadOnlyList<SerializableFieldInfo> dynamicFields
        )
        {
            IAssemblySymbol consumer = compilation.Assembly;
            var violations = new List<ReplicatedFieldViolation>();
            var seenNames = new HashSet<string>(StringComparer.Ordinal);
            foreach (INamedTypeSymbol current in SerializableOwnerHierarchy(symbol))
            {
                IEnumerable<ISymbol> members = GetWovenInheritedFields(current, compilation)
                    .Select(inherited => (ISymbol)inherited.Property)
                    .Concat(current.GetMembers().Where(member => member is IFieldSymbol));
                foreach (ISymbol field in members)
                {
                    if (field.IsStatic || field is IFieldSymbol { IsConst: true })
                    {
                        if (TryGetReplicationPolicy(field, out _, out _))
                        {
                            violations.Add(
                                new ReplicatedFieldViolation(
                                    field.Name,
                                    "static and const fields are not woven",
                                    field.Locations.FirstOrDefault() ?? Location.None
                                )
                            );
                        }
                        continue;
                    }
                    if (!seenNames.Add(field.Name))
                        continue;
                    if (!TryGetReplicationPolicy(field, out bool predict, out bool interpolate))
                        continue;

                    Location location = field.Locations.FirstOrDefault() ?? Location.None;
                    if (GeneratorFields.HasNonSerialized(field))
                    {
                        violations.Add(
                            new ReplicatedFieldViolation(
                                field.Name,
                                "[NonSerialized] excludes the field from ECS storage",
                                location
                            )
                        );
                        continue;
                    }
                    ITypeSymbol fieldType = field is IPropertySymbol property
                        ? property.Type
                        : ((IFieldSymbol)field).Type;
                    string? netSerializable = FindNetSerializable(
                        consumer,
                        fieldType,
                        field.Name,
                        field.Name,
                        new HashSet<ITypeSymbol>(SymbolEqualityComparer.Default)
                    );
                    if (netSerializable != null)
                    {
                        violations.Add(
                            new ReplicatedFieldViolation(
                                field.Name,
                                netSerializable
                                    + ", and INetSerializable types cannot be [Replicated] because "
                                    + "replication copies the field's native storage and never calls Write or Read",
                                location
                            )
                        );
                        continue;
                    }

                    FixedNativeFieldInfo[] matchingFixed = fixedFields
                        .Where(candidate =>
                            candidate.MemberPath.Count > 0
                            && string.Equals(candidate.MemberPath[0], field.Name, StringComparison.Ordinal)
                        )
                        .ToArray();
                    SerializableFieldInfo[] matchingDynamic = dynamicFields
                        .Where(candidate =>
                            candidate.MemberPath.Count > 0
                            && string.Equals(candidate.MemberPath[0], field.Name, StringComparison.Ordinal)
                        )
                        .ToArray();
                    if (matchingFixed.Length == 0 && matchingDynamic.Length == 0)
                    {
                        string reason =
                            field is IFieldSymbol { IsReadOnly: true } ? "readonly fields are not serialized"
                            : field.DeclaredAccessibility == Accessibility.Public
                            || GeneratorFields.HasSerializeField(field)
                                ? "the field type is unsupported or cannot be woven"
                            : "the field is not public and is missing [SerializeField]";
                        violations.Add(new ReplicatedFieldViolation(field.Name, reason, location));
                        continue;
                    }

                    if (
                        interpolate
                        && (
                            matchingDynamic.Length != 0
                            || matchingFixed.Any(candidate =>
                                GetEcsFixedFieldManifest(candidate.TypeName).TypeTag is not (0 or 3 or >= 8 and <= 11)
                            )
                        )
                    )
                    {
                        violations.Add(
                            new ReplicatedFieldViolation(
                                field.Name,
                                "interpolation requires fixed float, vector, or quaternion fields",
                                location
                            )
                        );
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

        /// <summary>
        /// Names the first type stored under <paramref name="type"/> that implements
        /// INetSerializable: the type itself, an array, list, set, dictionary or nullable
        /// element, or a field of a [Serializable] aggregate, which <paramref name="path"/>
        /// locates below the replicated field <paramref name="root"/>. Null when there is none.
        /// </summary>
        private static string? FindNetSerializable(
            IAssemblySymbol consumer,
            ITypeSymbol type,
            string root,
            string path,
            HashSet<ITypeSymbol> visited
        )
        {
            if (type is IArrayTypeSymbol array)
                return FindNetSerializable(consumer, array.ElementType, root, path, visited);
            if (type is not INamedTypeSymbol named || !visited.Add(named))
                return null;
            if (
                named.AllInterfaces.Any(candidate =>
                    GeneratorTypes.IsEngineType(candidate, "Acacia.Engine.Networking", "INetSerializable")
                )
            )
            {
                string at = path == root ? "" : $" at '{path}'";
                return $"'{named.CanonicalName()}'{at} implements INetSerializable";
            }
            if (
                named.OriginalDefinition.SpecialType == SpecialType.System_Nullable_T
                || GeneratorTypes.IsListType(named, out _)
                || GeneratorTypes.IsHashSetType(named, out _)
                || GeneratorTypes.IsDictionaryType(named, out _, out _)
            )
            {
                foreach (ITypeSymbol argument in named.TypeArguments)
                {
                    string? found = FindNetSerializable(consumer, argument, root, path, visited);
                    if (found != null)
                        return found;
                }
                return null;
            }
            if (!IsSerializableAggregateType(named))
                return null;
            foreach (IFieldSymbol field in GetSerializableAggregateFields(consumer, named))
            {
                string? found = FindNetSerializable(consumer, field.Type, root, path + "." + field.Name, visited);
                if (found != null)
                    return found;
            }
            return null;
        }

        private static bool TryGetReplicationPolicy(ISymbol field, out bool predict, out bool interpolate)
        {
            predict = false;
            interpolate = false;
            foreach (AttributeData attribute in field.GetAttributes())
            {
                if (
                    !GeneratorTypes.IsEngineType(
                        attribute.AttributeClass,
                        "Acacia.Engine.Networking",
                        "ReplicatedAttribute"
                    )
                )
                    continue;
                if (
                    attribute.ConstructorArguments.Length >= 1
                    && attribute.ConstructorArguments[0].Value is bool constructorPredict
                )
                {
                    predict = constructorPredict;
                }
                if (
                    attribute.ConstructorArguments.Length >= 2
                    && attribute.ConstructorArguments[1].Value is bool constructorInterpolate
                )
                    interpolate = constructorInterpolate;
                foreach (KeyValuePair<string, TypedConstant> argument in attribute.NamedArguments)
                {
                    if (
                        string.Equals(argument.Key, "Predict", StringComparison.Ordinal)
                        && argument.Value.Value is bool namedPredict
                    )
                    {
                        predict = namedPredict;
                    }
                    if (
                        string.Equals(argument.Key, "Interpolate", StringComparison.Ordinal)
                        && argument.Value.Value is bool namedInterpolate
                    )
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
            return (type.TypeKind == TypeKind.Class || type.TypeKind == TypeKind.Struct)
                && GeneratorTypes.HasSerializableAttribute(type);
        }

        /// <summary>
        /// Checks the aggregate shape of <paramref name="type"/> and collects its leaves. Without
        /// <paramref name="referenceBuilder"/> the check is shape-only: [Reference] contracts and
        /// constructor accessibility need the compilation and are left to the reporting pass.
        /// </summary>
        private static bool TryAnalyzeAggregateType(
            IAssemblySymbol consumer,
            INamedTypeSymbol type,
            bool collectionRole,
            string rootPath,
            out List<AggregateLeafInfo> leaves,
            out string error,
            ReferenceModelBuilder? referenceBuilder = null
        )
        {
            leaves = new List<AggregateLeafInfo>();
            var active = new HashSet<INamedTypeSymbol>(SymbolEqualityComparer.Default);
            var path = new List<IFieldSymbol>();
            return TryAnalyzeAggregateTypeRecursive(
                consumer,
                type,
                collectionRole,
                rootPath,
                path,
                active,
                0,
                leaves,
                out error,
                referenceBuilder
            );
        }

        private static bool TryAnalyzeAggregateTypeRecursive(
            IAssemblySymbol consumer,
            INamedTypeSymbol type,
            bool collectionRole,
            string rootPath,
            List<IFieldSymbol> path,
            HashSet<INamedTypeSymbol> active,
            int depth,
            List<AggregateLeafInfo> leaves,
            out string error,
            ReferenceModelBuilder? referenceBuilder
        )
        {
            string currentPath =
                path.Count == 0 ? rootPath : rootPath + "." + string.Join(".", path.Select(segment => segment.Name));
            string displayType = type.ClrName();

            if (depth >= MaxAggregateDepth)
            {
                error =
                    $"aggregate path '{currentPath}' of type '{displayType}' exceeds the maximum nesting depth of "
                    + $"{MaxAggregateDepth}";
                return false;
            }

            if (!active.Add(type))
            {
                error = $"aggregate path '{currentPath}' contains a cycle through type '{displayType}'";
                return false;
            }

            if (collectionRole && type.TypeKind != TypeKind.Struct)
            {
                error =
                    $"aggregate collection role '{currentPath}' uses class type '{displayType}'; only [Serializable] "
                    + "structs are supported";
                active.Remove(type);
                return false;
            }

            if (!TryValidateAggregateHierarchy(consumer, type, currentPath, out error))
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
                if (
                    referenceBuilder != null
                    && !GeneratorTypes.HasCallableParameterlessConstructor(type, referenceBuilder.Compilation)
                )
                {
                    error =
                        $"aggregate path '{currentPath}' uses class '{displayType}' without a parameterless "
                        + "constructor callable from generated code";
                    active.Remove(type);
                    return false;
                }
            }

            int leafCountBeforeType = leaves.Count;
            foreach (IFieldSymbol field in GetSerializableAggregateFields(consumer, type))
            {
                path.Add(field);
                string fieldPath = rootPath + "." + string.Join(".", path.Select(segment => segment.Name));
                ReferenceContractInfo? referenceContract = referenceBuilder?.AnalyzeField(field);
                if (HasReferenceAttribute(field) && referenceContract == null)
                {
                    error = $"aggregate path '{fieldPath}' has an invalid [Reference] contract";
                    path.RemoveAt(path.Count - 1);
                    active.Remove(type);
                    return false;
                }

                if (
                    referenceContract == null
                    && IsSerializableAggregateType(field.Type)
                    && field.Type is INamedTypeSymbol nestedAggregate
                )
                {
                    if (
                        !TryAnalyzeAggregateTypeRecursive(
                            consumer,
                            nestedAggregate,
                            collectionRole,
                            rootPath,
                            path,
                            active,
                            depth + 1,
                            leaves,
                            out error,
                            referenceBuilder
                        )
                    )
                    {
                        path.RemoveAt(path.Count - 1);
                        active.Remove(type);
                        return false;
                    }
                    path.RemoveAt(path.Count - 1);
                    continue;
                }

                string codeTypeName = field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string fullTypeName = field.Type.ClrName();
                SerializableFieldInfo? info = ClassifySerializableField(
                    consumer,
                    field.Name,
                    codeTypeName,
                    fullTypeName,
                    field.Type,
                    depth + 1,
                    referenceContract: referenceContract,
                    referenceBuilder: referenceBuilder
                );

                bool isFixedLeaf =
                    IsFixedNativeField(field) || (referenceContract != null && IsDirectReferenceFieldType(field.Type));
                bool isDynamicLeaf = info != null && IsNativeBackedDynamicField(info);
                if (collectionRole)
                {
                    if (
                        info != null
                        && (
                            info.Category == "array"
                            || info.Category == "list"
                            || info.Category == "dictionary"
                            || info.Category == "hashSet"
                        )
                    )
                    {
                        error =
                            $"aggregate collection layout '{fieldPath}' contains nested collection type '{fullTypeName}"
                            + "'";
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

                leaves.Add(new AggregateLeafInfo(path.ToArray(), info));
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
            IAssemblySymbol consumer,
            INamedTypeSymbol type,
            string currentPath,
            out string error
        )
        {
            List<INamedTypeSymbol> hierarchy = GetAggregateHierarchy(type);
            var serializedFields = new Dictionary<string, IFieldSymbol>(StringComparer.Ordinal);
            foreach (INamedTypeSymbol hierarchyType in hierarchy)
            {
                string hierarchyTypeName = hierarchyType.ClrName();
                if (!GeneratorTypes.HasSerializableAttribute(hierarchyType))
                {
                    error =
                        $"aggregate path '{currentPath}' uses type '{type.ClrName()}' with non-[Serializable] base "
                        + $"type '{hierarchyTypeName}'";
                    return false;
                }

                if (HasNonTrivialParameterlessConstructor(hierarchyType))
                {
                    error =
                        $"aggregate path '{currentPath}' uses type '{hierarchyTypeName}' whose parameterless "
                        + "constructor contains executable code";
                    return false;
                }

                foreach (IFieldSymbol field in hierarchyType.GetMembers().OfType<IFieldSymbol>())
                {
                    if (!GeneratorFields.IsSerialized(field, consumer))
                        continue;
                    if (serializedFields.TryGetValue(field.Name, out IFieldSymbol? hiddenField))
                    {
                        string hiddenTypeName = hiddenField.ContainingType.ClrName();
                        error =
                            $"aggregate path '{currentPath}.{field.Name}' has hidden duplicate serialized field name "
                            + $"'{field.Name}' across aggregate types '{hiddenTypeName}' and '{hierarchyTypeName}'";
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
            return type.ClrName() == "System.ValueType";
        }

        private static bool HasNonTrivialParameterlessConstructor(INamedTypeSymbol type)
        {
            IMethodSymbol? constructor = type.InstanceConstructors.FirstOrDefault(candidate =>
                candidate.Parameters.Length == 0
            );
            if (constructor == null || constructor.IsImplicitlyDeclared)
                return false;
            if (constructor.DeclaringSyntaxReferences.Length == 0)
                return true;

            foreach (SyntaxReference syntaxReference in constructor.DeclaringSyntaxReferences)
            {
                if (syntaxReference.GetSyntax() is not ConstructorDeclarationSyntax declaration)
                    return true;
                if (
                    declaration.Initializer != null
                    || declaration.ExpressionBody != null
                    || (declaration.Body != null && declaration.Body.Statements.Count > 0)
                )
                {
                    return true;
                }
            }
            return false;
        }

        /// <summary>
        /// The serialized fields of aggregate <paramref name="type"/> under the shared rule, base
        /// fields first. The weaver resolves aggregate members by name and rejects two serialized
        /// fields that share one, so <see cref="TryValidateAggregateHierarchy"/> reports that first.
        /// </summary>
        private static List<IFieldSymbol> GetSerializableAggregateFields(
            IAssemblySymbol consumer,
            INamedTypeSymbol type
        ) => GeneratorFields.Collect(type, consumer, IsAggregateHierarchyTerminator, baseFirst: true);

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
