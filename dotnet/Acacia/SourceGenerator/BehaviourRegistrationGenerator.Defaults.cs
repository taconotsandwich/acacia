using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Operations;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private static FieldDefaultInfo GetFieldDefaultInfo(IFieldSymbol field, Compilation compilation)
        {
            string csharpDefault = GetCSharpDefaultValueJson(field.Type);
            foreach (SyntaxReference syntaxReference in field.DeclaringSyntaxReferences)
            {
                SyntaxNode syntax = syntaxReference.GetSyntax();
                VariableDeclaratorSyntax? declarator = syntax as VariableDeclaratorSyntax;
                if (declarator == null)
                {
                    declarator = syntax
                        .DescendantNodesAndSelf()
                        .OfType<VariableDeclaratorSyntax>()
                        .FirstOrDefault(candidate => candidate.Identifier.ValueText == field.Name);
                }

                if (declarator?.Initializer == null)
                    continue;

                SemanticModel semanticModel = compilation.GetSemanticModel(declarator.SyntaxTree);
                IOperation? operation = semanticModel.GetOperation(declarator.Initializer.Value);
                if (
                    operation != null
                    && TrySerializeDefaultOperation(
                        operation,
                        field.Type,
                        descriptorValues: false,
                        out string initializerJson
                    )
                )
                {
                    string? descriptorDefault = TrySerializeDefaultOperation(
                        operation,
                        field.Type,
                        descriptorValues: true,
                        out string descriptorJson
                    )
                        ? descriptorJson
                        : null;
                    return new FieldDefaultInfo(true, initializerJson, descriptorDefault);
                }

                // Keep hasInitializer=false for an initializer outside the deterministic
                // surface. The IL weaver treats a constructor store with this policy as
                // a hard error, preventing it from silently dropping a value the
                // generator could not faithfully encode.
                return new FieldDefaultInfo(false, csharpDefault, null);
            }

            string? zeroDescriptorDefault = TrySerializeDescriptorZero(
                compilation.Assembly,
                field.Type,
                out string zeroDescriptorJson
            )
                ? zeroDescriptorJson
                : null;
            return new FieldDefaultInfo(false, csharpDefault, zeroDescriptorDefault);
        }

        private static IReadOnlyDictionary<string, FieldDefaultInfo> GetAggregateLeafDefaults(
            IFieldSymbol rootField,
            List<AggregateLeafInfo> leaves,
            Compilation compilation
        )
        {
            if (
                TryGetAggregateLeafDefaults(
                    rootField,
                    leaves,
                    compilation,
                    out Dictionary<string, FieldDefaultInfo> defaults,
                    out _
                )
            )
            {
                return defaults;
            }

            var fallback = new Dictionary<string, FieldDefaultInfo>(StringComparer.Ordinal);
            foreach (AggregateLeafInfo leaf in leaves)
            {
                string defaultJson = GetCSharpDefaultValueJson(leaf.Field.Type);
                string? descriptorJson = TrySerializeDescriptorZero(
                    compilation.Assembly,
                    leaf.Field.Type,
                    out string descriptorZero
                )
                    ? descriptorZero
                    : null;
                fallback[string.Join(".", leaf.RelativePath)] = new FieldDefaultInfo(
                    false,
                    defaultJson,
                    descriptorJson
                );
            }
            return fallback;
        }

        private static bool TryGetAggregateLeafDefaults(
            IFieldSymbol rootField,
            List<AggregateLeafInfo> leaves,
            Compilation compilation,
            out Dictionary<string, FieldDefaultInfo> defaults,
            out string error
        )
        {
            defaults = new Dictionary<string, FieldDefaultInfo>(StringComparer.Ordinal);
            IOperation? rootOperation = TryGetFieldInitializerOperation(
                rootField,
                compilation,
                out IOperation? initializer
            )
                ? initializer
                : null;
            bool rootHasInitializer = rootOperation != null;

            if (rootField.Type is not INamedTypeSymbol rootType)
            {
                error = $"aggregate field '{rootField.Name}' does not resolve to a named type";
                return false;
            }

            var leafLookup = leaves.ToDictionary(
                leaf => string.Join(".", leaf.RelativePath),
                leaf => leaf,
                StringComparer.Ordinal
            );
            return TryEvaluateAggregateDefaults(
                rootType,
                rootOperation,
                rootType.TypeKind == TypeKind.Class,
                rootHasInitializer,
                rootField.Name,
                new List<string>(),
                leafLookup,
                compilation,
                defaults,
                out error
            );
        }

        private static bool TryEvaluateAggregateDefaults(
            INamedTypeSymbol type,
            IOperation? valueOperation,
            bool constructWhenMissing,
            bool inheritedInitializer,
            string rootPath,
            List<string> path,
            IReadOnlyDictionary<string, AggregateLeafInfo> leaves,
            Compilation compilation,
            Dictionary<string, FieldDefaultInfo> defaults,
            out string error
        )
        {
            valueOperation = valueOperation == null ? null : UnwrapDefaultOperation(valueOperation);
            IObjectCreationOperation? creation = valueOperation as IObjectCreationOperation;
            bool isNullOrDefault =
                valueOperation is IDefaultValueOperation
                || (valueOperation?.ConstantValue.HasValue == true && valueOperation.ConstantValue.Value == null);
            bool constructed =
                creation != null
                || (valueOperation == null && constructWhenMissing)
                || (isNullOrDefault && type.TypeKind == TypeKind.Class);

            if (creation != null && !SymbolEqualityComparer.Default.Equals(creation.Type, type))
            {
                string currentPath = path.Count == 0 ? rootPath : rootPath + "." + string.Join(".", path);
                string declaredType = type.ClrName();
                string constructedType = creation.Type?.ClrName() ?? "<unknown>";
                error =
                    $"aggregate initializer at '{currentPath}' constructs runtime type "
                    + $"'{constructedType}', but by-value aggregates require the exact declared type "
                    + $"'{declaredType}'";
                return false;
            }

            if (creation != null && creation.Arguments.Length != 0)
            {
                string currentPath = path.Count == 0 ? rootPath : rootPath + "." + string.Join(".", path);
                error = $"aggregate initializer at '{currentPath}' calls a non-parameterless constructor";
                return false;
            }
            if (valueOperation != null && creation == null && !isNullOrDefault)
            {
                string currentPath = path.Count == 0 ? rootPath : rootPath + "." + string.Join(".", path);
                error = $"aggregate initializer at '{currentPath}' is not a default or object creation expression";
                return false;
            }

            if (
                !TryGetAggregateObjectInitializerAssignments(
                    creation,
                    out IReadOnlyDictionary<IFieldSymbol, IOperation> assignments
                )
            )
            {
                string currentPath = path.Count == 0 ? rootPath : rootPath + "." + string.Join(".", path);
                error =
                    $"aggregate initializer at '{currentPath}' contains a property, member, or collection initializer";
                return false;
            }
            foreach (IFieldSymbol field in GetSerializableAggregateFields(compilation.Assembly, type))
            {
                path.Add(field.Name);
                string relativePath = string.Join(".", path);
                string fullPath = rootPath + "." + relativePath;
                IOperation? memberOperation = null;
                bool memberHasInitializer = inheritedInitializer;
                if (assignments.TryGetValue(field, out IOperation? assigned))
                {
                    memberOperation = assigned;
                    memberHasInitializer = true;
                }
                else if (
                    constructed
                    && TryGetFieldInitializerOperation(field, compilation, out IOperation? declaredInitializer)
                )
                {
                    memberOperation = declaredInitializer;
                    memberHasInitializer = true;
                }

                if (IsSerializableAggregateType(field.Type) && field.Type is INamedTypeSymbol nestedType)
                {
                    bool nestedConstructWhenMissing = nestedType.TypeKind == TypeKind.Class;
                    if (
                        !TryEvaluateAggregateDefaults(
                            nestedType,
                            memberOperation,
                            nestedConstructWhenMissing,
                            memberHasInitializer,
                            rootPath,
                            path,
                            leaves,
                            compilation,
                            defaults,
                            out error
                        )
                    )
                    {
                        path.RemoveAt(path.Count - 1);
                        return false;
                    }
                    path.RemoveAt(path.Count - 1);
                    continue;
                }

                if (!leaves.TryGetValue(relativePath, out AggregateLeafInfo? leaf))
                {
                    error = $"aggregate default path '{fullPath}' is not present in the analyzed layout";
                    path.RemoveAt(path.Count - 1);
                    return false;
                }

                string defaultJson;
                string? descriptorJson;
                if (memberOperation != null)
                {
                    if (
                        !TrySerializeDefaultOperation(
                            memberOperation,
                            field.Type,
                            descriptorValues: false,
                            out defaultJson
                        )
                    )
                    {
                        error = $"aggregate initializer at '{fullPath}' cannot be represented in native defaults";
                        path.RemoveAt(path.Count - 1);
                        return false;
                    }
                    descriptorJson = TrySerializeDefaultOperation(
                        memberOperation,
                        field.Type,
                        descriptorValues: true,
                        out string serializedDescriptor
                    )
                        ? serializedDescriptor
                        : null;
                }
                else
                {
                    defaultJson = GetCSharpDefaultValueJson(field.Type);
                    descriptorJson = TrySerializeDescriptorZero(
                        compilation.Assembly,
                        field.Type,
                        out string descriptorZero
                    )
                        ? descriptorZero
                        : null;
                }

                defaults[relativePath] = new FieldDefaultInfo(memberHasInitializer, defaultJson, descriptorJson);
                path.RemoveAt(path.Count - 1);
            }

            error = string.Empty;
            return true;
        }

        private static bool TryGetAggregateObjectInitializerAssignments(
            IObjectCreationOperation? creation,
            out IReadOnlyDictionary<IFieldSymbol, IOperation> assignments
        )
        {
            var collected = new Dictionary<IFieldSymbol, IOperation>(SymbolEqualityComparer.Default);
            if (creation?.Initializer == null)
            {
                assignments = collected;
                return true;
            }

            foreach (IOperation initializer in creation.Initializer.Initializers)
            {
                if (
                    initializer is not ISimpleAssignmentOperation assignment
                    || UnwrapDefaultOperation(assignment.Target) is not IFieldReferenceOperation fieldReference
                )
                {
                    assignments = collected;
                    return false;
                }
                collected[fieldReference.Field] = assignment.Value;
            }
            assignments = collected;
            return true;
        }

        private static bool TryGetFieldInitializerOperation(
            IFieldSymbol field,
            Compilation compilation,
            out IOperation? operation
        )
        {
            foreach (SyntaxReference syntaxReference in field.DeclaringSyntaxReferences)
            {
                SyntaxNode syntax = syntaxReference.GetSyntax();
                VariableDeclaratorSyntax? declarator = syntax as VariableDeclaratorSyntax;
                if (declarator == null)
                {
                    declarator = syntax
                        .DescendantNodesAndSelf()
                        .OfType<VariableDeclaratorSyntax>()
                        .FirstOrDefault(candidate => candidate.Identifier.ValueText == field.Name);
                }
                if (declarator?.Initializer == null)
                    continue;
                operation = compilation
                    .GetSemanticModel(declarator.SyntaxTree)
                    .GetOperation(declarator.Initializer.Value);
                return operation != null;
            }
            operation = null;
            return false;
        }

        private static string GetCSharpDefaultValueJson(ITypeSymbol type)
        {
            if (type.IsReferenceType || type is IArrayTypeSymbol)
                return "null";

            if (
                type is INamedTypeSymbol nullableType
                && nullableType.OriginalDefinition.SpecialType == SpecialType.System_Nullable_T
            )
            {
                return "null";
            }

            if (type.TypeKind == TypeKind.Enum)
                return "0";

            switch (type.SpecialType)
            {
                case SpecialType.System_Boolean:
                    return "false";
                case SpecialType.System_Char:
                case SpecialType.System_SByte:
                case SpecialType.System_Byte:
                case SpecialType.System_Int16:
                case SpecialType.System_UInt16:
                case SpecialType.System_Int32:
                case SpecialType.System_UInt32:
                case SpecialType.System_Int64:
                case SpecialType.System_UInt64:
                    return "0";
                case SpecialType.System_Single:
                case SpecialType.System_Double:
                    return "0.0";
            }

            string fullTypeName = type.ClrName();
            switch (fullTypeName)
            {
                case "System.Numerics.Vector2":
                    return "[0.0,0.0]";
                case "System.Numerics.Vector3":
                    return "[0.0,0.0,0.0]";
                case "System.Numerics.Vector4":
                case "System.Numerics.Quaternion":
                case "Acacia.Engine.Mathematics.Color":
                case "Acacia.Engine.Mathematics.Color32":
                    return "[0.0,0.0,0.0,0.0]";
                default:
                    return "null";
            }
        }

        /// <summary>
        /// JSON for a field initializer: the runtime default value when
        /// <paramref name="descriptorValues"/> is false, the descriptor manifest default
        /// (enum member names, chars and large ulongs as strings) when true.
        /// </summary>
        private static bool TrySerializeDefaultOperation(
            IOperation operation,
            ITypeSymbol targetType,
            bool descriptorValues,
            out string json
        )
        {
            operation = UnwrapDefaultOperation(operation);

            if (operation is IDefaultValueOperation)
            {
                if (operation.SemanticModel?.Compilation.Assembly is not IAssemblySymbol consumer)
                {
                    json = string.Empty;
                    return false;
                }
                if (IsSerializableStructType(targetType))
                    return TrySerializeAggregateZero(consumer, targetType, descriptorValues, out json);
                if (descriptorValues)
                    return TrySerializeDescriptorZero(consumer, targetType, out json);
                json = GetCSharpDefaultValueJson(targetType);
                return true;
            }

            if (operation.ConstantValue.HasValue)
            {
                // A descriptor constant is final; a runtime constant the target type
                // cannot hold falls through to the shapes below.
                if (descriptorValues)
                    return TrySerializeDescriptorConstant(operation.ConstantValue.Value, targetType, out json);
                if (TrySerializeConstant(operation.ConstantValue.Value, targetType, out json))
                    return true;
            }

            if (
                targetType.SpecialType == SpecialType.System_String
                && operation is IFieldReferenceOperation stringField
                && stringField.Field.IsStatic
                && stringField.Field.Name == "Empty"
                && stringField.Field.ContainingType.SpecialType == SpecialType.System_String
            )
            {
                json = "\"\"";
                return true;
            }

            if (TrySerializeKnownNumericsValue(operation, targetType, out json))
                return true;

            if (
                IsSerializableStructType(targetType)
                && TrySerializeAggregateValue(operation, targetType, descriptorValues, out json)
            )
            {
                return true;
            }

            if (operation is ICollectionExpressionOperation collectionExpression)
            {
                return TrySerializeCollectionExpression(collectionExpression, targetType, descriptorValues, out json);
            }

            if (
                !descriptorValues
                && TryGetAssetRefType(targetType, out _, out _)
                && operation is IObjectCreationOperation assetRefCreation
                && assetRefCreation.Arguments.Length == 0
            )
            {
                json = "null";
                return true;
            }

            if (targetType is IArrayTypeSymbol arrayType)
            {
                if (operation is IArrayInitializerOperation arrayInitializer)
                    return TrySerializeSequence(
                        arrayInitializer.ElementValues,
                        arrayType.ElementType,
                        descriptorValues,
                        out json
                    );

                if (operation is IArrayCreationOperation arrayCreation)
                    return TrySerializeArrayCreation(arrayCreation, arrayType, descriptorValues, out json);

                if (
                    operation is IInvocationOperation invocation
                    && invocation.TargetMethod.Name == "Empty"
                    && invocation.TargetMethod.ContainingType.SpecialType == SpecialType.System_Array
                    && invocation.Arguments.Length == 0
                )
                {
                    json = "[]";
                    return true;
                }
            }

            if (
                GeneratorTypes.IsListType(targetType, out ITypeSymbol? elementType)
                && operation is IObjectCreationOperation listCreation
            )
            {
                return TrySerializeListCreation(listCreation, elementType!, descriptorValues, out json);
            }

            if (
                GeneratorTypes.IsDictionaryType(targetType, out ITypeSymbol? keyType, out ITypeSymbol? valueType)
                && operation is IObjectCreationOperation dictionaryCreation
            )
            {
                return TrySerializeDictionaryCreation(
                    dictionaryCreation,
                    keyType!,
                    valueType!,
                    descriptorValues,
                    out json
                );
            }

            if (
                GeneratorTypes.IsHashSetType(targetType, out ITypeSymbol? setElementType)
                && operation is IObjectCreationOperation hashSetCreation
            )
            {
                return TrySerializeHashSetCreation(hashSetCreation, setElementType!, descriptorValues, out json);
            }

            json = string.Empty;
            return false;
        }
    }
}
