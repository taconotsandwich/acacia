using System;
using System.Collections.Generic;
using System.Linq;
using Acacia.Shared;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private static EcsFixedFieldManifest GetEcsFixedFieldManifest(string typeName)
        {
            switch (typeName)
            {
                case "float":
                    return new EcsFixedFieldManifest("f32", 4, 4, ScriptFieldTagContract.F32);
                case "int":
                    return new EcsFixedFieldManifest("i32", 4, 4, ScriptFieldTagContract.I32);
                case "bool":
                    return new EcsFixedFieldManifest("u8", 1, 1, ScriptFieldTagContract.Bool);
                case "double":
                    return new EcsFixedFieldManifest("f64", 8, 8, ScriptFieldTagContract.F64);
                case "long":
                    return new EcsFixedFieldManifest("i64", 8, 8, ScriptFieldTagContract.I64);
                case "short":
                    return new EcsFixedFieldManifest("i16", 2, 2, ScriptFieldTagContract.I16);
                case "uint":
                    return new EcsFixedFieldManifest("u32", 4, 4, ScriptFieldTagContract.U32);
                case "ulong":
                    return new EcsFixedFieldManifest("u64", 8, 8, ScriptFieldTagContract.U64);
                case "byte":
                    return new EcsFixedFieldManifest("u8", 1, 1, ScriptFieldTagContract.U8);
                case "sbyte":
                    return new EcsFixedFieldManifest("i8", 1, 1, ScriptFieldTagContract.I8);
                case "ushort":
                    return new EcsFixedFieldManifest("u16", 2, 2, ScriptFieldTagContract.U16);
                case "char":
                    return new EcsFixedFieldManifest("u16", 2, 2, ScriptFieldTagContract.Char);
                case "System.Numerics.Vector2":
                    return new EcsFixedFieldManifest("[f32; 2]", 8, 4, ScriptFieldTagContract.Vector2);
                case "System.Numerics.Vector3":
                    return new EcsFixedFieldManifest("[f32; 3]", 12, 4, ScriptFieldTagContract.Vector3);
                case "System.Numerics.Vector4":
                    return new EcsFixedFieldManifest("[f32; 4]", 16, 4, ScriptFieldTagContract.Vector4);
                case "System.Numerics.Quaternion":
                    return new EcsFixedFieldManifest("[f32; 4]", 16, 4, ScriptFieldTagContract.Quaternion);
                case "assetRef":
                    return new EcsFixedFieldManifest("[u8; 16]", 16, 1, ScriptFieldTagContract.AssetRef);
                // Node/component world references: a 16-byte NodeId UUID (tag 18).
                // The native side remaps this UUID when instantiating a node asset.
                case "nodeRef":
                case "componentRef":
                    return new EcsFixedFieldManifest("[u8; 16]", 16, 1, ScriptFieldTagContract.WorldRef);
                case "reference":
                    return new EcsFixedFieldManifest("u64", 8, 8, ScriptFieldTagContract.ReferenceRid);
                default:
                    throw new InvalidOperationException("Unsupported ECS fixed field type: " + typeName);
            }
        }

        private static EcsDynamicFieldManifest GetEcsDynamicFieldManifest(SerializableFieldInfo field)
        {
            switch (field.Category)
            {
                case "string":
                    return new EcsDynamicFieldManifest(
                        ScriptFieldTagContract.DynamicScalarKind,
                        0,
                        0,
                        DynamicTagForCategory(field.Category, field.EnumUnderlyingType)
                    );
                case "array":
                    return new EcsDynamicFieldManifest(
                        ScriptFieldTagContract.DynamicArrayKind,
                        DynamicElementTag(field.ElementCategory, field.ElementEnumUnderlyingType),
                        0,
                        0
                    );
                case "list":
                    return new EcsDynamicFieldManifest(
                        ScriptFieldTagContract.DynamicListKind,
                        DynamicElementTag(field.ElementCategory, field.ElementEnumUnderlyingType),
                        0,
                        0
                    );
                case "dictionary":
                    return new EcsDynamicFieldManifest(
                        ScriptFieldTagContract.DynamicDictionaryKind,
                        0,
                        DynamicTagForCategory(field.KeyCategory, field.KeyEnumUnderlyingType),
                        DynamicElementTag(field.ValueCategory, field.ValueEnumUnderlyingType)
                    );
                case "hashSet":
                    return new EcsDynamicFieldManifest(
                        ScriptFieldTagContract.DynamicSetKind,
                        DynamicElementTag(field.ElementCategory, field.ElementEnumUnderlyingType),
                        0,
                        0
                    );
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
                case "assetRef":
                    return ScriptFieldTagContract.AssetRef;
                case "nodeRef":
                case "componentRef":
                    return ScriptFieldTagContract.WorldRef;
                case "serializable":
                    return ScriptFieldTagContract.Aggregate;
                case "reference":
                    return ScriptFieldTagContract.ReferenceRid;
                default:
                    return DynamicTagForCategory(category, enumUnderlyingType);
            }
        }

        private static byte DynamicTagForCategory(string? category, string? enumUnderlyingType)
        {
            if (category == "enum")
                return DynamicTagForClrType(enumUnderlyingType);

            switch (category)
            {
                case "float":
                    return ScriptFieldTagContract.F32;
                case "int":
                    return ScriptFieldTagContract.I32;
                case "bool":
                    return ScriptFieldTagContract.Bool;
                case "double":
                    return ScriptFieldTagContract.F64;
                case "long":
                    return ScriptFieldTagContract.I64;
                case "short":
                    return ScriptFieldTagContract.I16;
                case "uint":
                    return ScriptFieldTagContract.U32;
                case "ulong":
                    return ScriptFieldTagContract.U64;
                case "Vector2":
                    return ScriptFieldTagContract.Vector2;
                case "Vector3":
                    return ScriptFieldTagContract.Vector3;
                case "Vector4":
                    return ScriptFieldTagContract.Vector4;
                case "Quaternion":
                    return ScriptFieldTagContract.Quaternion;
                case "byte":
                    return ScriptFieldTagContract.U8;
                case "string":
                    return ScriptFieldTagContract.String;
                case "sbyte":
                    return ScriptFieldTagContract.I8;
                case "ushort":
                    return ScriptFieldTagContract.U16;
                case "char":
                    return ScriptFieldTagContract.Char;
                case "serializable":
                    return ScriptFieldTagContract.Aggregate;
                case "reference":
                    return ScriptFieldTagContract.ReferenceRid;
                default:
                    throw new InvalidOperationException("Unsupported ECS dynamic scalar category: " + category);
            }
        }

        private static byte DynamicTagForClrType(string? clrType)
        {
            switch (clrType)
            {
                case "System.Single":
                    return ScriptFieldTagContract.F32;
                case "System.Int32":
                    return ScriptFieldTagContract.I32;
                case "System.Boolean":
                    return ScriptFieldTagContract.Bool;
                case "System.Double":
                    return ScriptFieldTagContract.F64;
                case "System.Int64":
                    return ScriptFieldTagContract.I64;
                case "System.Int16":
                    return ScriptFieldTagContract.I16;
                case "System.UInt32":
                    return ScriptFieldTagContract.U32;
                case "System.UInt64":
                    return ScriptFieldTagContract.U64;
                case "System.Byte":
                    return ScriptFieldTagContract.U8;
                case "System.SByte":
                    return ScriptFieldTagContract.I8;
                case "System.UInt16":
                    return ScriptFieldTagContract.U16;
                case "System.Char":
                    return ScriptFieldTagContract.Char;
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

            if (!GeneratorTypes.InheritsFrom(symbol, BehaviourName))
            {
                return null;
            }

            if (IsUnsupportedScriptShape(symbol))
            {
                return null;
            }

            IAssemblySymbol consumer = ctx.SemanticModel.Compilation.Assembly;
            var violations = new List<NativeFieldViolationEntry>();
            foreach (IFieldSymbol field in symbol.GetMembers().OfType<IFieldSymbol>())
            {
                if (!GeneratorFields.IsSerialized(field, consumer) || HasReferenceAttribute(field))
                    continue;

                if (IsFixedNativeField(field))
                    continue;

                string fullTypeName = field.Type.ClrName();

                string codeTypeName = field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                SerializableFieldInfo? info = ClassifySerializableField(
                    consumer,
                    field.Name,
                    codeTypeName,
                    fullTypeName,
                    field.Type
                );

                bool hasAggregateContract =
                    IsSerializableAggregateType(field.Type) || GetCollectionAggregateRoles(field.Type).Count > 0;
                if (!hasAggregateContract && (info == null || !IsSerializerSupportedField(info)))
                {
                    violations.Add(new NativeFieldViolationEntry(field.Name, fullTypeName));
                }
            }

            if (violations.Count == 0)
            {
                return null;
            }

            return new NativeFieldViolation(symbol.Name, violations, classDecl.Identifier.GetLocation());
        }

        private static NativeAggregateViolation? GetNativeAggregateViolation(GeneratorSyntaxContext ctx)
        {
            ClassDeclarationSyntax classDecl = (ClassDeclarationSyntax)ctx.Node;
            if (
                ctx.SemanticModel.GetDeclaredSymbol(classDecl) is not INamedTypeSymbol symbol
                || symbol.IsAbstract
                || !GeneratorTypes.InheritsFrom(symbol, BehaviourName)
                || IsUnsupportedScriptShape(symbol)
            )
            {
                return null;
            }

            var sites = new List<NativeAggregateViolationSite>();
            Compilation compilation = ctx.SemanticModel.Compilation;
            IAssemblySymbol consumer = compilation.Assembly;
            var referenceBuilder = new ReferenceModelBuilder(compilation);
            foreach (IFieldSymbol field in OwnerSerializedFields(symbol, consumer))
            {
                Location fieldLocation = field.Locations.FirstOrDefault(location => location.IsInSource)
                    ?? classDecl.Identifier.GetLocation();
                if (HasReferenceAttribute(field))
                    continue;
                if (field.Type is INamedTypeSymbol aggregateType && IsSerializableAggregateType(field.Type))
                {
                    if (
                        !TryAnalyzeAggregateType(
                            consumer,
                            aggregateType,
                            collectionRole: false,
                            field.Name,
                            out List<AggregateLeafInfo> leaves,
                            out string layoutError,
                            referenceBuilder
                        )
                    )
                    {
                        sites.Add(
                            new NativeAggregateViolationSite(
                                field.Name,
                                layoutError,
                                isInitializer: false,
                                fieldLocation
                            )
                        );
                        continue;
                    }

                    if (!TryGetAggregateLeafDefaults(field, leaves, compilation, out _, out string initializerError))
                    {
                        sites.Add(
                            new NativeAggregateViolationSite(
                                field.Name,
                                initializerError,
                                isInitializer: true,
                                GetFieldInitializerLocation(field) ?? fieldLocation
                            )
                        );
                    }
                    continue;
                }

                List<AggregateRoleInfo> roles = GetCollectionAggregateRoles(field.Type);
                bool rolesValid = roles.Count > 0;
                foreach (AggregateRoleInfo role in roles)
                {
                    if (
                        !TryAnalyzeAggregateType(
                            consumer,
                            role.Type,
                            collectionRole: true,
                            field.Name + "." + role.Name,
                            out List<AggregateLeafInfo> roleLeaves,
                            out string roleError,
                            referenceBuilder
                        )
                    )
                    {
                        rolesValid = false;
                        sites.Add(
                            new NativeAggregateViolationSite(
                                field.Name + "." + role.Name,
                                roleError,
                                isInitializer: false,
                                fieldLocation
                            )
                        );
                    }
                    else if (role.Name == "key")
                    {
                        AggregateLeafInfo? referenceLeaf = roleLeaves.FirstOrDefault(leaf =>
                            leaf.FieldInfo.ReferenceContract != null
                        );
                        if (referenceLeaf != null)
                        {
                            rolesValid = false;
                            string referencePath = string.Join(".", referenceLeaf.RelativePath);
                            sites.Add(
                                new NativeAggregateViolationSite(
                                    field.Name + ".key",
                                    $"dictionary key layout '{field.Name}.key.{referencePath}' contains RID identity; "
                                        + "RID dictionary keys are forbidden",
                                    isInitializer: false,
                                    fieldLocation
                                )
                            );
                        }
                    }
                }

                if (
                    roles.Count > 0
                    && rolesValid
                    && TryGetFieldInitializerOperation(field, compilation, out IOperation? initializer)
                    && initializer != null
                    && !TrySerializeDefaultOperation(initializer, field.Type, descriptorValues: false, out _)
                )
                {
                    sites.Add(
                        new NativeAggregateViolationSite(
                            field.Name,
                            $"aggregate collection initializer at '{field.Name}' contains a non-defaultable value",
                            isInitializer: true,
                            GetFieldInitializerLocation(field) ?? fieldLocation
                        )
                    );
                }
            }

            return sites.Count == 0
                ? null
                : new NativeAggregateViolation(
                    symbol.ToDisplayString(SymbolDisplayFormat.CSharpErrorMessageFormat),
                    sites
                );
        }

        private static List<AggregateRoleInfo> GetCollectionAggregateRoles(ITypeSymbol type)
        {
            var roles = new List<AggregateRoleInfo>();
            if (
                type is IArrayTypeSymbol array
                && array.Rank == 1
                && array.ElementType is INamedTypeSymbol arrayElement
                && IsSerializableAggregateType(arrayElement)
            )
            {
                roles.Add(new AggregateRoleInfo("element", arrayElement));
                return roles;
            }

            if (
                GeneratorTypes.IsListType(type, out ITypeSymbol? listElement)
                && listElement is INamedTypeSymbol listAggregate
                && IsSerializableAggregateType(listAggregate)
            )
            {
                roles.Add(new AggregateRoleInfo("element", listAggregate));
                return roles;
            }

            if (
                GeneratorTypes.IsHashSetType(type, out ITypeSymbol? setElement)
                && setElement is INamedTypeSymbol setAggregate
                && IsSerializableAggregateType(setAggregate)
            )
            {
                roles.Add(new AggregateRoleInfo("element", setAggregate));
                return roles;
            }

            if (GeneratorTypes.IsDictionaryType(type, out ITypeSymbol? keyType, out ITypeSymbol? valueType))
            {
                if (keyType is INamedTypeSymbol keyAggregate && IsSerializableAggregateType(keyAggregate))
                {
                    roles.Add(new AggregateRoleInfo("key", keyAggregate));
                }
                if (valueType is INamedTypeSymbol valueAggregate && IsSerializableAggregateType(valueAggregate))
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
                    declarator = syntax
                        .DescendantNodesAndSelf()
                        .OfType<VariableDeclaratorSyntax>()
                        .FirstOrDefault(candidate => candidate.Identifier.ValueText == field.Name);
                }
                if (declarator?.Initializer != null)
                    return declarator.Initializer.GetLocation();
            }
            return null;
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

            if (!GeneratorTypes.InheritsFrom(symbol, BehaviourName))
            {
                return null;
            }

            if (!IsUnsupportedScriptShape(symbol))
            {
                return null;
            }

            return new UnsupportedScriptShapeViolation(
                symbol.ToDisplayString(SymbolDisplayFormat.CSharpErrorMessageFormat),
                classDecl.Identifier.GetLocation()
            );
        }
    }
}
