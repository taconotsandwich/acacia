using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.Globalization;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Operations;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private static EcsFixedFieldManifest GetEcsFixedFieldManifest(string typeName)
        {
            switch (typeName)
            {
                case "float": return new EcsFixedFieldManifest("f32", 4, 4, 0);
                case "int": return new EcsFixedFieldManifest("i32", 4, 4, 1);
                case "bool": return new EcsFixedFieldManifest("u8", 1, 1, 2);
                case "double": return new EcsFixedFieldManifest("f64", 8, 8, 3);
                case "long": return new EcsFixedFieldManifest("i64", 8, 8, 4);
                case "short": return new EcsFixedFieldManifest("i16", 2, 2, 5);
                case "uint": return new EcsFixedFieldManifest("u32", 4, 4, 6);
                case "ulong": return new EcsFixedFieldManifest("u64", 8, 8, 7);
                case "byte": return new EcsFixedFieldManifest("u8", 1, 1, 12);
                case "sbyte": return new EcsFixedFieldManifest("i8", 1, 1, 14);
                case "ushort": return new EcsFixedFieldManifest("u16", 2, 2, 15);
                case "char": return new EcsFixedFieldManifest("u16", 2, 2, 16);
                case "System.Numerics.Vector2": return new EcsFixedFieldManifest("[f32; 2]", 8, 4, 8);
                case "System.Numerics.Vector3": return new EcsFixedFieldManifest("[f32; 3]", 12, 4, 9);
                case "System.Numerics.Vector4": return new EcsFixedFieldManifest("[f32; 4]", 16, 4, 10);
                case "System.Numerics.Quaternion": return new EcsFixedFieldManifest("[f32; 4]", 16, 4, 11);
                case "assetRef": return new EcsFixedFieldManifest("[u8; 16]", 16, 1, 17);
                // Node/component world references: a 16-byte NodeId UUID (tag 18).
                // The native side remaps this UUID when instantiating a node asset.
                case "nodeRef": return new EcsFixedFieldManifest("[u8; 16]", 16, 1, 18);
                case "componentRef": return new EcsFixedFieldManifest("[u8; 16]", 16, 1, 18);
                case "reference": return new EcsFixedFieldManifest("u64", 8, 8, 20);
                default:
                    throw new InvalidOperationException("Unsupported ECS fixed field type: " + typeName);
            }
        }

        private static EcsDynamicFieldManifest GetEcsDynamicFieldManifest(SerializableFieldInfo field)
        {
            switch (field.Category)
            {
                case "string":
                    return new EcsDynamicFieldManifest(0, 0, 0, DynamicTagForCategory(field.Category, field.EnumUnderlyingType));
                case "array":
                    return new EcsDynamicFieldManifest(1, DynamicElementTag(field.ElementCategory, field.ElementEnumUnderlyingType), 0, 0);
                case "list":
                    return new EcsDynamicFieldManifest(2, DynamicElementTag(field.ElementCategory, field.ElementEnumUnderlyingType), 0, 0);
                case "dictionary":
                    return new EcsDynamicFieldManifest(
                        3,
                        0,
                        DynamicTagForCategory(field.KeyCategory, field.KeyEnumUnderlyingType),
                        DynamicElementTag(field.ValueCategory, field.ValueEnumUnderlyingType));
                case "hashSet":
                    return new EcsDynamicFieldManifest(
                        4,
                        DynamicElementTag(field.ElementCategory, field.ElementEnumUnderlyingType),
                        0,
                        0);
                default:
                    throw new InvalidOperationException("Unsupported ECS dynamic field category: " + field.Category);
            }
        }

        /// <summary>
        /// The dynamic element tag for an array/list element category. Reference
        /// elements map to the fixed ref tags (<c>assetRef</c> → 17, <c>nodeRef</c>
        /// and <c>componentRef</c> → 18); everything else is a scalar/string tag.
        /// Kept distinct from <see cref="DynamicTagForCategory"/> so that dictionary
        /// key/value tags (which forbid references) never resolve to a ref tag.
        /// </summary>
        private static byte DynamicElementTag(string? category, string? enumUnderlyingType)
        {
            switch (category)
            {
                case "assetRef": return 17;
                case "nodeRef":
                case "componentRef": return 18;
                case "serializable": return 19;
                case "reference": return 20;
                default: return DynamicTagForCategory(category, enumUnderlyingType);
            }
        }

        private static byte DynamicTagForCategory(string? category, string? enumUnderlyingType)
        {
            if (category == "enum")
                return DynamicTagForClrType(enumUnderlyingType);

            switch (category)
            {
                case "float": return 0;
                case "int": return 1;
                case "bool": return 2;
                case "double": return 3;
                case "long": return 4;
                case "short": return 5;
                case "uint": return 6;
                case "ulong": return 7;
                case "Vector2": return 8;
                case "Vector3": return 9;
                case "Vector4": return 10;
                case "Quaternion": return 11;
                case "byte": return 12;
                case "string": return 13;
                case "sbyte": return 14;
                case "ushort": return 15;
                case "char": return 16;
                case "serializable": return 19;
                case "reference": return 20;
                default:
                    throw new InvalidOperationException("Unsupported ECS dynamic scalar category: " + category);
            }
        }

        private static byte DynamicTagForClrType(string? clrType)
        {
            switch (clrType)
            {
                case "System.Single": return 0;
                case "System.Int32": return 1;
                case "System.Boolean": return 2;
                case "System.Double": return 3;
                case "System.Int64": return 4;
                case "System.Int16": return 5;
                case "System.UInt32": return 6;
                case "System.UInt64": return 7;
                case "System.Byte": return 12;
                case "System.SByte": return 14;
                case "System.UInt16": return 15;
                case "System.Char": return 16;
                default:
                    throw new InvalidOperationException("Unsupported ECS dynamic scalar CLR type: " + clrType);
            }
        }

        /// <summary>
        /// Check for serialized fields that cannot be represented by the ECS data layer.
        /// </summary>
        private static NativeFieldViolation? GetNativeFieldViolation(GeneratorSyntaxContext ctx)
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

            var violations = new List<NativeFieldViolationEntry>();
            foreach (ISymbol member in symbol.GetMembers())
            {
                if (member is not IFieldSymbol field)
                    continue;
                if (field.IsStatic || field.IsConst)
                    continue;

                if (HasAttribute(field, "NonSerializedAttribute"))
                    continue;
                if (HasReferenceAttribute(field))
                    continue;

                bool isPublic = field.DeclaredAccessibility == Accessibility.Public;
                bool hasSerializeField = HasAttribute(field, "SerializeFieldAttribute");

                if (!isPublic && !hasSerializeField)
                    continue;

                if (IsFixedNativeField(field))
                    continue;

                string fullTypeName = field.Type.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);

                string codeTypeName = field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                SerializableFieldInfo? info = ClassifySerializableField(field.Name, codeTypeName, fullTypeName, field.Type);

                bool hasAggregateContract = IsSerializableAggregateType(field.Type) ||
                    GetCollectionAggregateRoles(field.Type).Count > 0;
                if (!hasAggregateContract && (info == null || !IsSerializerSupportedField(info)))
                {
                    violations.Add(new NativeFieldViolationEntry(field.Name, fullTypeName));
                }
            }

            if (violations.Count == 0)
            {
                return null;
            }

            return new NativeFieldViolation(
                symbol.Name,
                violations,
                classDecl.Identifier.GetLocation());
        }

        private static NativeAggregateViolation? GetNativeAggregateViolation(GeneratorSyntaxContext ctx)
        {
            ClassDeclarationSyntax classDecl = (ClassDeclarationSyntax)ctx.Node;
            if (ctx.SemanticModel.GetDeclaredSymbol(classDecl) is not INamedTypeSymbol symbol ||
                symbol.IsAbstract ||
                !InheritsFrom(symbol, BehaviourName) ||
                IsUnsupportedScriptShape(symbol))
            {
                return null;
            }

            var sites = new List<NativeAggregateViolationSite>();
            Compilation compilation = ctx.SemanticModel.Compilation;
            var referenceBuilder = new ReferenceModelBuilder(compilation);
            foreach (IFieldSymbol field in GetSerializedScriptFields(symbol))
            {
                Location fieldLocation = field.Locations.FirstOrDefault(
                    location => location.IsInSource) ?? classDecl.Identifier.GetLocation();
                if (HasReferenceAttribute(field))
                    continue;
                if (field.Type is INamedTypeSymbol aggregateType &&
                    IsSerializableAggregateType(field.Type))
                {
                    if (!TryAnalyzeAggregateType(
                        aggregateType,
                        collectionRole: false,
                        field.Name,
                        out List<AggregateLeafInfo> leaves,
                        out string layoutError,
                        referenceBuilder))
                    {
                        sites.Add(new NativeAggregateViolationSite(
                            field.Name,
                            layoutError,
                            isInitializer: false,
                            fieldLocation));
                        continue;
                    }

                    if (!TryGetAggregateLeafDefaults(
                        field,
                        leaves,
                        compilation,
                        out _,
                        out string initializerError))
                    {
                        sites.Add(new NativeAggregateViolationSite(
                            field.Name,
                            initializerError,
                            isInitializer: true,
                            GetFieldInitializerLocation(field) ?? fieldLocation));
                    }
                    continue;
                }

                List<AggregateRoleInfo> roles = GetCollectionAggregateRoles(field.Type);
                bool rolesValid = roles.Count > 0;
                foreach (AggregateRoleInfo role in roles)
                {
                    if (!TryAnalyzeAggregateType(
                        role.Type,
                        collectionRole: true,
                        field.Name + "." + role.Name,
                        out List<AggregateLeafInfo> roleLeaves,
                        out string roleError,
                        referenceBuilder))
                    {
                        rolesValid = false;
                        sites.Add(new NativeAggregateViolationSite(
                            field.Name + "." + role.Name,
                            roleError,
                            isInitializer: false,
                            fieldLocation));
                    }
                    else if (role.Name == "key")
                    {
                        AggregateLeafInfo? referenceLeaf = roleLeaves.FirstOrDefault(
                            leaf => leaf.FieldInfo.ReferenceContract != null);
                        if (referenceLeaf != null)
                        {
                            rolesValid = false;
                            string referencePath = string.Join(".", referenceLeaf.RelativePath);
                            sites.Add(new NativeAggregateViolationSite(
                                field.Name + ".key",
                                $"dictionary key layout '{field.Name}.key.{referencePath}' contains RID identity; RID dictionary keys are forbidden",
                                isInitializer: false,
                                fieldLocation));
                        }
                    }
                }

                if (roles.Count > 0 && rolesValid &&
                    TryGetFieldInitializerOperation(field, compilation, out IOperation? initializer) &&
                    initializer != null &&
                    !TrySerializeDefaultOperation(initializer, field.Type, out _))
                {
                    sites.Add(new NativeAggregateViolationSite(
                        field.Name,
                        $"aggregate collection initializer at '{field.Name}' contains a non-defaultable value",
                        isInitializer: true,
                        GetFieldInitializerLocation(field) ?? fieldLocation));
                }
            }

            return sites.Count == 0
                ? null
                : new NativeAggregateViolation(
                    symbol.ToDisplayString(SymbolDisplayFormat.CSharpErrorMessageFormat),
                    sites);
        }

        private static List<AggregateRoleInfo> GetCollectionAggregateRoles(ITypeSymbol type)
        {
            var roles = new List<AggregateRoleInfo>();
            if (type is IArrayTypeSymbol array &&
                array.Rank == 1 &&
                array.ElementType is INamedTypeSymbol arrayElement &&
                IsSerializableAggregateType(arrayElement))
            {
                roles.Add(new AggregateRoleInfo("element", arrayElement));
                return roles;
            }

            if (IsListType(type, out ITypeSymbol? listElement) &&
                listElement is INamedTypeSymbol listAggregate &&
                IsSerializableAggregateType(listAggregate))
            {
                roles.Add(new AggregateRoleInfo("element", listAggregate));
                return roles;
            }

            if (IsHashSetType(type, out ITypeSymbol? setElement) &&
                setElement is INamedTypeSymbol setAggregate &&
                IsSerializableAggregateType(setAggregate))
            {
                roles.Add(new AggregateRoleInfo("element", setAggregate));
                return roles;
            }

            if (IsDictionaryType(type, out ITypeSymbol? keyType, out ITypeSymbol? valueType))
            {
                if (keyType is INamedTypeSymbol keyAggregate &&
                    IsSerializableAggregateType(keyAggregate))
                {
                    roles.Add(new AggregateRoleInfo("key", keyAggregate));
                }
                if (valueType is INamedTypeSymbol valueAggregate &&
                    IsSerializableAggregateType(valueAggregate))
                {
                    roles.Add(new AggregateRoleInfo("value", valueAggregate));
                }
            }
            return roles;
        }

        private static Location? GetFieldInitializerLocation(IFieldSymbol field)
        {
            foreach (SyntaxReference syntaxReference in field.DeclaringSyntaxReferences)
            {
                SyntaxNode syntax = syntaxReference.GetSyntax();
                VariableDeclaratorSyntax? declarator = syntax as VariableDeclaratorSyntax;
                if (declarator == null)
                {
                    declarator = syntax.DescendantNodesAndSelf()
                        .OfType<VariableDeclaratorSyntax>()
                        .FirstOrDefault(candidate => candidate.Identifier.ValueText == field.Name);
                }
                if (declarator?.Initializer != null)
                    return declarator.Initializer.GetLocation();
            }
            return null;
        }

        private static PartialRequirementViolation? GetPartialRequirementViolation(GeneratorSyntaxContext ctx)
        {
            ClassDeclarationSyntax classDecl = (ClassDeclarationSyntax)ctx.Node;

            if (classDecl.Modifiers.Any(SyntaxKind.PartialKeyword))
            {
                return null;
            }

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

            var fields = new List<string>();
            var seenNames = new HashSet<string>();
            INamedTypeSymbol? current = symbol;
            while (current != null && !IsExactEngineType(current, BehaviourName))
            {
                bool isDerived = !SymbolEqualityComparer.Default.Equals(current, symbol);
                foreach (ISymbol member in current.GetMembers())
                {
                    if (member is not IFieldSymbol field)
                        continue;
                    if (field.IsStatic || field.IsConst)
                        continue;
                    if (!seenNames.Add(field.Name))
                        continue;
                    if (HasAttribute(field, "NonSerializedAttribute"))
                        continue;

                    bool isPublic = field.DeclaredAccessibility == Accessibility.Public;
                    bool hasSerializeField = HasAttribute(field, "SerializeFieldAttribute");
                    if (isDerived)
                    {
                        if (isPublic || (hasSerializeField && IsInheritedFieldAccessible(field)))
                        {
                            fields.Add(field.Name);
                        }
                    }
                    else if (isPublic || hasSerializeField)
                    {
                        fields.Add(field.Name);
                    }
                }
                current = current.BaseType;
            }

            if (fields.Count == 0)
            {
                return null;
            }

            return new PartialRequirementViolation(
                symbol.Name,
                fields,
                classDecl.Identifier.GetLocation());
        }

        private static UnsupportedScriptShapeViolation? GetUnsupportedScriptShapeViolation(GeneratorSyntaxContext ctx)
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

            if (!IsUnsupportedScriptShape(symbol))
            {
                return null;
            }

            return new UnsupportedScriptShapeViolation(
                symbol.ToDisplayString(SymbolDisplayFormat.CSharpErrorMessageFormat),
                classDecl.Identifier.GetLocation());
        }

    }
}
