using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Diagnostics;

namespace Acacia.Analyzers
{
    public sealed partial class TwinCheckAnalyzer
    {
        private static void MatchTypeMembers(
            CompilationAnalysisContext context,
            Compilation compilation,
            INamedTypeSymbol csType,
            RustApiCatalog.RustTypeInfo rustType,
            List<RustApiCatalog.RustMember>? moduleFreeItems,
            bool isDataEnumStruct,
            bool isDataEnumAbstractRecord,
            HashSet<string> matchedRustMembers,
            HashSet<string> matchedRustVariants,
            HashSet<RustApiCatalog.RustMember> matchedFreeItems,
            Dictionary<RustApiCatalog.RustMember, string>? matchedFreeItemTwins)
        {
            if (csType.TypeKind == TypeKind.Enum)
            {
                foreach (IFieldSymbol enumMember in csType.GetMembers().OfType<IFieldSymbol>())
                {
                    if (enumMember.IsImplicitlyDeclared || enumMember.DeclaredAccessibility != Accessibility.Public)
                    {
                        continue;
                    }

                    RustApiCatalog.RustMember? rustVariant = rustType.Variants.FirstOrDefault(
                        v => string.Equals(v.Name, enumMember.Name, StringComparison.Ordinal));
                    if (rustVariant != null)
                    {
                        matchedRustVariants.Add(rustVariant.Name);
                    }
                    else
                    {
                        context.ReportDiagnostic(Diagnostic.Create(
                            DiagnosticDescriptors.MissingRustTwin,
                            PrimaryLocation(enumMember),
                            "enum member",
                            csType.Name + "." + enumMember.Name));
                    }
                }

                return;
            }

            var methodFamilies = new Dictionary<string, List<IMethodSymbol>>(StringComparer.Ordinal);
            var ctors = new List<IMethodSymbol>();

            foreach (ISymbol member in csType.GetMembers())
            {
                if (member.IsImplicitlyDeclared || member.DeclaredAccessibility != Accessibility.Public)
                {
                    continue;
                }

                if (member is INamedTypeSymbol)
                {
                    continue;
                }

                if (member is IMethodSymbol method)
                {
                    if (method.MethodKind == MethodKind.Constructor)
                    {
                        if (!TwinForwardingDetector.IsForwardingConstructor(method, compilation))
                        {
                            ctors.Add(method);
                        }

                        continue;
                    }

                    if (method.MethodKind != MethodKind.Ordinary || IsLanguageObjectMethod(method))
                    {
                        continue;
                    }

                    if (TwinForwardingDetector.IsForwardingOverload(method, compilation))
                    {
                        continue;
                    }

                    if (!methodFamilies.TryGetValue(method.Name, out List<IMethodSymbol>? family))
                    {
                        family = new List<IMethodSymbol>();
                        methodFamilies[method.Name] = family;
                    }

                    family.Add(method);
                    continue;
                }

                if (member is IPropertySymbol prop)
                {
                    if (LanguageObjectProperties.Contains(prop.Name) || prop.IsIndexer)
                    {
                        continue;
                    }

                    if (isDataEnumStruct && string.Equals(prop.Name, "Kind", StringComparison.Ordinal))
                    {
                        continue;
                    }

                    if (isDataEnumStruct && MatchDataEnumFactoryOrField(prop.Name, rustType, matchedRustVariants))
                    {
                        continue;
                    }

                    bool matched = MatchPropertyToRust(prop, rustType, matchedRustMembers);
                    if (moduleFreeItems != null && prop.IsStatic)
                    {
                        matched |= MatchPropertyToFreeItems(
                            csType.Name,
                            prop,
                            moduleFreeItems,
                            matchedFreeItems,
                            matchedFreeItemTwins);
                    }

                    if (!matched)
                    {
                        context.ReportDiagnostic(Diagnostic.Create(
                            DiagnosticDescriptors.MissingRustTwin,
                            PrimaryLocation(prop),
                            "property",
                            csType.Name + "." + prop.Name));
                    }

                    continue;
                }

                if (member is IFieldSymbol field)
                {
                    if (isDataEnumStruct && MatchDataEnumFactoryOrField(field.Name, rustType, matchedRustVariants))
                    {
                        continue;
                    }

                    bool matched = MatchFieldOrConstToRust(field.Name, rustType, matchedRustMembers);
                    if (moduleFreeItems != null && (field.IsStatic || field.IsConst))
                    {
                        matched |= MatchConstToFreeItems(
                            csType.Name,
                            field.Name,
                            moduleFreeItems,
                            matchedFreeItems,
                            matchedFreeItemTwins);
                    }

                    if (!matched)
                    {
                        context.ReportDiagnostic(Diagnostic.Create(
                            DiagnosticDescriptors.MissingRustTwin,
                            PrimaryLocation(field),
                            field.IsConst ? "constant" : "field",
                            csType.Name + "." + field.Name));
                    }

                    continue;
                }

                if (member is IEventSymbol evt)
                {
                    if (!MatchFieldOrConstToRust(evt.Name, rustType, matchedRustMembers))
                    {
                        context.ReportDiagnostic(Diagnostic.Create(
                            DiagnosticDescriptors.MissingRustTwin,
                            PrimaryLocation(evt),
                            "event",
                            csType.Name + "." + evt.Name));
                    }
                }
            }

            // Constructors <-> `new`, or a struct literal when the Rust struct has no `new`
            // and the parameters match all Rust public fields in declaration order.
            if (ctors.Count > 0 && !isDataEnumAbstractRecord)
            {
                bool matchedAnyNew = false;
                foreach (RustApiCatalog.RustMember rm in rustType.Members)
                {
                    if (rm.Kind == "method"
                        && (rm.Name == "new"
                            || (ctors.Count > 1 && rm.Name.StartsWith("new_", StringComparison.Ordinal))))
                    {
                        matchedRustMembers.Add(rm.Name);
                        matchedAnyNew = true;
                    }
                }

                if (!matchedAnyNew)
                {
                    bool canMatchStructLiteral = !rustType.HasNewMethod
                        && rustType.EffectiveKind == "struct"
                        && rustType.OrderedPublicFields.Count > 0;
                    foreach (IMethodSymbol ctor in ctors)
                    {
                        if (canMatchStructLiteral && ConstructorMatchesStructFields(ctor, rustType.OrderedPublicFields))
                        {
                            continue;
                        }

                        context.ReportDiagnostic(Diagnostic.Create(
                            DiagnosticDescriptors.MissingRustTwin,
                            PrimaryLocation(ctor),
                            "constructor",
                            csType.Name + ".ctor"));
                    }
                }
            }

            // Match method families <-> `name`, `name_<words>`, or `Try<Op>` <-> fallible `<op>`.
            foreach (KeyValuePair<string, List<IMethodSymbol>> kvp in methodFamilies)
            {
                string methodName = kvp.Key;
                List<IMethodSymbol> family = kvp.Value;

                if (isDataEnumStruct && MatchDataEnumFactoryOrField(methodName, rustType, matchedRustVariants))
                {
                    continue;
                }

                bool matched = MatchMethodFamilyToMembers(methodName, family, rustType.Members, matchedRustMembers);
                if (moduleFreeItems != null && family.Any(m => m.IsStatic))
                {
                    matched |= MatchMethodFamilyToFreeItems(
                        csType.Name,
                        methodName,
                        family,
                        moduleFreeItems,
                        matchedFreeItems,
                        matchedFreeItemTwins);
                }

                if (!matched)
                {
                    context.ReportDiagnostic(Diagnostic.Create(
                        DiagnosticDescriptors.MissingRustTwin,
                        PrimaryLocation(family[0]),
                        "method",
                        csType.Name + "." + methodName));
                }
            }
        }

        private static bool ConstructorMatchesStructFields(IMethodSymbol ctor, List<string> orderedPubFields)
        {
            if (ctor.Parameters.Length != orderedPubFields.Count)
            {
                return false;
            }

            for (int i = 0; i < orderedPubFields.Count; i++)
            {
                string paramNorm = NameConventions.NormalizeIdentifierWords(ctor.Parameters[i].Name);
                string fieldNorm = NameConventions.NormalizeIdentifierWords(orderedPubFields[i]);
                if (!string.Equals(paramNorm, fieldNorm, StringComparison.Ordinal))
                {
                    return false;
                }
            }

            return true;
        }

        private static bool IsTryOutBoolOverload(IMethodSymbol method)
        {
            if (method.Name.Length <= 3
                || !method.Name.StartsWith("Try", StringComparison.Ordinal)
                || !char.IsUpper(method.Name[3]))
            {
                return false;
            }

            return method.ReturnType.SpecialType == SpecialType.System_Boolean
                && method.Parameters.Any(p => p.RefKind == RefKind.Out);
        }

        private static bool MatchMethodFamilyToMembers(
            string methodName,
            List<IMethodSymbol> family,
            List<RustApiCatalog.RustMember> rustMembers,
            HashSet<string> matchedRustMembers)
        {
            string norm = NameConventions.NormalizeIdentifierWords(methodName);
            string snake = NameConventions.ToSnakeCase(methodName);
            bool isOverloadFamily = family.Count > 1;

            bool hasTryOutBool = family.Any(IsTryOutBoolOverload);
            string? tryOpNorm = hasTryOutBool
                ? NameConventions.NormalizeIdentifierWords(methodName.Substring(3))
                : null;
            string? tryOpSnake = hasTryOutBool
                ? NameConventions.ToSnakeCase(methodName.Substring(3))
                : null;

            bool matched = false;
            foreach (RustApiCatalog.RustMember rm in rustMembers)
            {
                if (rm.Normalized == norm
                    || (isOverloadFamily && rm.Name.StartsWith(snake + "_", StringComparison.Ordinal)))
                {
                    matchedRustMembers.Add(rm.Name);
                    matched = true;
                }
                else if (hasTryOutBool && rm.IsFallible && tryOpNorm != null && tryOpSnake != null
                    && (rm.Normalized == tryOpNorm
                        || (isOverloadFamily && rm.Name.StartsWith(tryOpSnake + "_", StringComparison.Ordinal))))
                {
                    matchedRustMembers.Add(rm.Name);
                    matched = true;
                }
            }

            return matched;
        }

        private static bool MatchMethodFamilyToFreeItems(
            string csTypeName,
            string methodName,
            List<IMethodSymbol> family,
            List<RustApiCatalog.RustMember> freeItems,
            HashSet<RustApiCatalog.RustMember> matchedFreeItems,
            Dictionary<RustApiCatalog.RustMember, string>? matchedFreeItemTwins)
        {
            string norm = NameConventions.NormalizeIdentifierWords(methodName);
            string snake = NameConventions.ToSnakeCase(methodName);
            bool isOverloadFamily = family.Count > 1;

            bool hasTryOutBool = family.Any(IsTryOutBoolOverload);
            string? tryOpNorm = hasTryOutBool
                ? NameConventions.NormalizeIdentifierWords(methodName.Substring(3))
                : null;
            string? tryOpSnake = hasTryOutBool
                ? NameConventions.ToSnakeCase(methodName.Substring(3))
                : null;

            bool matched = false;
            foreach (RustApiCatalog.RustMember item in freeItems)
            {
                if (item.Kind != "fn")
                {
                    continue;
                }

                if (item.Normalized == norm
                    || (isOverloadFamily && item.Name.StartsWith(snake + "_", StringComparison.Ordinal)))
                {
                    matchedFreeItems.Add(item);
                    if (matchedFreeItemTwins != null && !matchedFreeItemTwins.ContainsKey(item))
                    {
                        matchedFreeItemTwins[item] = csTypeName + "." + methodName;
                    }

                    matched = true;
                }
                else if (hasTryOutBool && item.IsFallible && tryOpNorm != null && tryOpSnake != null
                    && (item.Normalized == tryOpNorm
                        || (isOverloadFamily && item.Name.StartsWith(tryOpSnake + "_", StringComparison.Ordinal))))
                {
                    matchedFreeItems.Add(item);
                    if (matchedFreeItemTwins != null && !matchedFreeItemTwins.ContainsKey(item))
                    {
                        matchedFreeItemTwins[item] = csTypeName + "." + methodName;
                    }

                    matched = true;
                }
            }

            return matched;
        }

        private static bool MatchPropertyToFreeItems(
            string csTypeName,
            IPropertySymbol prop,
            List<RustApiCatalog.RustMember> freeItems,
            HashSet<RustApiCatalog.RustMember> matchedFreeItems,
            Dictionary<RustApiCatalog.RustMember, string>? matchedFreeItemTwins)
        {
            string norm = NameConventions.NormalizeIdentifierWords(prop.Name);
            string getNorm = "get" + norm;
            string isNorm = "is" + norm;
            string setNorm = "set" + norm;
            bool hasPublicSetter = prop.SetMethod != null
                && prop.SetMethod.DeclaredAccessibility == Accessibility.Public;

            bool matched = false;
            foreach (RustApiCatalog.RustMember item in freeItems)
            {
                if (item.Normalized == norm || item.Normalized == getNorm || item.Normalized == isNorm)
                {
                    matchedFreeItems.Add(item);
                    if (matchedFreeItemTwins != null && !matchedFreeItemTwins.ContainsKey(item))
                    {
                        matchedFreeItemTwins[item] = csTypeName + "." + prop.Name;
                    }

                    matched = true;
                }
                else if (hasPublicSetter && item.Normalized == setNorm)
                {
                    matchedFreeItems.Add(item);
                    if (matchedFreeItemTwins != null && !matchedFreeItemTwins.ContainsKey(item))
                    {
                        matchedFreeItemTwins[item] = csTypeName + "." + prop.Name;
                    }

                    matched = true;
                }
            }

            return matched;
        }

        private static bool MatchConstToFreeItems(
            string csTypeName,
            string csName,
            List<RustApiCatalog.RustMember> freeItems,
            HashSet<RustApiCatalog.RustMember> matchedFreeItems,
            Dictionary<RustApiCatalog.RustMember, string>? matchedFreeItemTwins)
        {
            string norm = NameConventions.NormalizeIdentifierWords(csName);
            bool matched = false;
            foreach (RustApiCatalog.RustMember item in freeItems)
            {
                if (item.Kind == "const" && item.Normalized == norm)
                {
                    matchedFreeItems.Add(item);
                    if (matchedFreeItemTwins != null && !matchedFreeItemTwins.ContainsKey(item))
                    {
                        matchedFreeItemTwins[item] = csTypeName + "." + csName;
                    }

                    matched = true;
                }
            }

            return matched;
        }

        private static bool MatchDataEnumFactoryOrField(
            string csMemberName,
            RustApiCatalog.RustTypeInfo rustType,
            HashSet<string> matchedRustVariants)
        {
            if (rustType.EffectiveKind != "data_enum")
            {
                return false;
            }

            RustApiCatalog.RustMember? variant = rustType.Variants.FirstOrDefault(
                v => string.Equals(v.Name, csMemberName, StringComparison.Ordinal));
            if (variant != null)
            {
                matchedRustVariants.Add(variant.Name);
                return true;
            }

            string norm = NameConventions.NormalizeIdentifierWords(csMemberName);
            foreach (List<RustApiCatalog.RustMember> fields in rustType.VariantFields.Values)
            {
                if (fields.Any(f => f.Normalized == norm))
                {
                    return true;
                }
            }

            return false;
        }

        private static bool MatchPropertyToRust(
            IPropertySymbol prop,
            RustApiCatalog.RustTypeInfo rustType,
            HashSet<string> matchedRustMembers)
        {
            string norm = NameConventions.NormalizeIdentifierWords(prop.Name);
            string getNorm = "get" + norm;
            string isNorm = "is" + norm;
            string setNorm = "set" + norm;
            bool hasPublicSetter = prop.SetMethod != null
                && prop.SetMethod.DeclaredAccessibility == Accessibility.Public;

            bool matched = false;
            foreach (RustApiCatalog.RustMember rm in rustType.Members)
            {
                if (rm.Normalized == norm || rm.Normalized == getNorm || rm.Normalized == isNorm)
                {
                    matchedRustMembers.Add(rm.Name);
                    matched = true;
                }
                else if (hasPublicSetter && rm.Normalized == setNorm)
                {
                    matchedRustMembers.Add(rm.Name);
                    matched = true;
                }
            }

            return matched;
        }

        private static bool MatchFieldOrConstToRust(
            string csName,
            RustApiCatalog.RustTypeInfo rustType,
            HashSet<string> matchedRustMembers)
        {
            string norm = NameConventions.NormalizeIdentifierWords(csName);
            bool matched = false;
            foreach (RustApiCatalog.RustMember rm in rustType.Members)
            {
                if (rm.Normalized == norm)
                {
                    matchedRustMembers.Add(rm.Name);
                    matched = true;
                }
            }

            return matched;
        }

        private static RustApiCatalog.RustTypeInfo? FindRustTwinType(
            INamedTypeSymbol csType,
            INamedTypeSymbol? assetBaseType,
            INamedTypeSymbol? exceptionBaseType,
            RustApiCatalog catalog)
        {
            if (catalog.TypesByName.TryGetValue(csType.Name, out RustApiCatalog.RustTypeInfo? direct))
            {
                return direct;
            }

            // Asset handle rule: <Name>Asset <-> <Name>.
            if (assetBaseType != null
                && DerivesFrom(csType, assetBaseType)
                && csType.Name.EndsWith("Asset", StringComparison.Ordinal))
            {
                string stripped = csType.Name.Substring(0, csType.Name.Length - "Asset".Length);
                if (catalog.TypesByName.TryGetValue(stripped, out RustApiCatalog.RustTypeInfo? assetTwin))
                {
                    return assetTwin;
                }
            }

            // C# interface I<Trait> <-> Rust trait <Trait>.
            if (csType.TypeKind == TypeKind.Interface
                && csType.Name.Length > 1
                && csType.Name[0] == 'I'
                && char.IsUpper(csType.Name[1]))
            {
                string traitName = csType.Name.Substring(1);
                if (catalog.TypesByName.TryGetValue(traitName, out RustApiCatalog.RustTypeInfo? traitTwin)
                    && traitTwin.EffectiveKind == "trait")
                {
                    return traitTwin;
                }
            }

            // C# <X>Exception <-> Rust <X>Error (same subject only).
            if (exceptionBaseType != null
                && DerivesFrom(csType, exceptionBaseType)
                && csType.Name.EndsWith("Exception", StringComparison.Ordinal)
                && csType.Name.Length > "Exception".Length)
            {
                string subject = csType.Name.Substring(0, csType.Name.Length - "Exception".Length);
                if (catalog.TypesByName.TryGetValue(subject + "Error", out RustApiCatalog.RustTypeInfo? errorTwin))
                {
                    return errorTwin;
                }
            }

            return null;
        }

        private static bool IsLanguageObjectMethod(IMethodSymbol method)
        {
            if (LanguageObjectMethods.Contains(method.Name))
            {
                return true;
            }

            foreach (IMethodSymbol ifaceMethod in method.ExplicitInterfaceImplementations)
            {
                string? ns = ifaceMethod.ContainingType?.ContainingNamespace?.ToDisplayString();
                if (ns != null && ns.StartsWith("System", StringComparison.Ordinal))
                {
                    return true;
                }
            }

            return false;
        }

        private static bool DerivesFrom(INamedTypeSymbol candidate, INamedTypeSymbol baseType)
        {
            INamedTypeSymbol? current = candidate.BaseType;
            while (current != null)
            {
                if (SymbolEqualityComparer.Default.Equals(current, baseType))
                {
                    return true;
                }

                current = current.BaseType;
            }

            return false;
        }

        private static void CollectPublicTypes(INamespaceSymbol ns, List<INamedTypeSymbol> result)
        {
            foreach (INamedTypeSymbol type in ns.GetTypeMembers())
            {
                CollectPublicTypeRecursive(type, result);
            }

            foreach (INamespaceSymbol child in ns.GetNamespaceMembers())
            {
                CollectPublicTypes(child, result);
            }
        }

        private static void CollectPublicTypeRecursive(INamedTypeSymbol type, List<INamedTypeSymbol> result)
        {
            if (type.DeclaredAccessibility != Accessibility.Public || type.IsImplicitlyDeclared)
            {
                return;
            }

            result.Add(type);
            foreach (INamedTypeSymbol nested in type.GetTypeMembers())
            {
                CollectPublicTypeRecursive(nested, result);
            }
        }

        private static Location PrimaryLocation(ISymbol symbol)
        {
            return symbol.Locations.IsEmpty ? Location.None : symbol.Locations[0];
        }

        private static string TypeKindLabel(INamedTypeSymbol type)
        {
            if (type.IsRecord)
            {
                return type.TypeKind == TypeKind.Struct ? "record struct" : "record";
            }

            return type.TypeKind.ToString().ToLowerInvariant();
        }
    }
}
