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
            TwinReport report,
            Compilation compilation,
            INamedTypeSymbol csType,
            RustApiCatalog.RustTypeInfo rustType,
            List<RustApiCatalog.RustMember>? moduleFreeItems,
            bool isDataEnumStruct,
            bool isDataEnumAbstractRecord,
            HashSet<string> matchedRustMembers,
            HashSet<string> matchedRustVariants,
            HashSet<RustApiCatalog.RustMember> matchedFreeItems,
            Dictionary<RustApiCatalog.RustMember, string>? matchedFreeItemTwins
        )
        {
            string membersScope = TwinReport.MembersScope(rustType.Name);
            if (csType.TypeKind == TypeKind.Enum)
            {
                foreach (IFieldSymbol enumMember in csType.GetMembers().OfType<IFieldSymbol>())
                {
                    if (
                        enumMember.IsImplicitlyDeclared
                        || enumMember.DeclaredAccessibility != Accessibility.Public
                        || HasNoRustTwin(enumMember)
                    )
                    {
                        continue;
                    }

                    RustApiCatalog.RustMember? rustVariant = rustType.Variants.FirstOrDefault(v =>
                        string.Equals(v.Name, enumMember.Name, StringComparison.Ordinal)
                    );
                    if (rustVariant != null)
                    {
                        matchedRustVariants.Add(rustVariant.Name);
                    }
                    else
                    {
                        report.CsMissing(
                            TwinReport.VariantsScope(rustType.Name),
                            PrimaryLocation(enumMember),
                            "enum member",
                            csType.Name + "." + enumMember.Name,
                            enumMember.Name
                        );
                    }
                }

                return;
            }

            var methodFamilies = new Dictionary<string, List<IMethodSymbol>>(StringComparer.Ordinal);
            var ctors = new List<IMethodSymbol>();

            foreach (ISymbol member in csType.GetMembers())
            {
                if (
                    member.IsImplicitlyDeclared
                    || member.DeclaredAccessibility != Accessibility.Public
                    || HasNoRustTwin(member)
                )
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
                            matchedFreeItemTwins
                        );
                    }

                    if (!matched)
                    {
                        report.CsMissing(
                            membersScope,
                            PrimaryLocation(prop),
                            "property",
                            csType.Name + "." + prop.Name,
                            prop.Name
                        );
                    }

                    continue;
                }

                if (member is IFieldSymbol field)
                {
                    if (isDataEnumStruct && MatchDataEnumFactoryOrField(field.Name, rustType, matchedRustVariants))
                    {
                        continue;
                    }

                    bool matched = MatchFieldOrConstToRust(field, rustType, matchedRustMembers);
                    if (moduleFreeItems != null && (field.IsStatic || field.IsConst))
                    {
                        matched |= MatchConstToFreeItems(
                            csType.Name,
                            field.Name,
                            moduleFreeItems,
                            matchedFreeItems,
                            matchedFreeItemTwins
                        );
                    }

                    if (!matched)
                    {
                        report.CsMissing(
                            membersScope,
                            PrimaryLocation(field),
                            field.IsConst ? "constant" : "field",
                            csType.Name + "." + field.Name,
                            field.Name
                        );
                    }

                    continue;
                }

                if (member is IEventSymbol evt)
                {
                    if (!MatchFieldOrConstToRust(evt, rustType, matchedRustMembers))
                    {
                        report.CsMissing(
                            membersScope,
                            PrimaryLocation(evt),
                            "event",
                            csType.Name + "." + evt.Name,
                            evt.Name
                        );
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
                    if (
                        rm.Kind == "method"
                        && (
                            rm.Name == "new"
                            || (ctors.Count > 1 && rm.Name.StartsWith("new_", StringComparison.Ordinal))
                        )
                    )
                    {
                        matchedRustMembers.Add(rm.Name);
                        matchedAnyNew = true;
                    }
                }

                if (!matchedAnyNew)
                {
                    bool canMatchStructLiteral =
                        !rustType.HasNewMethod
                        && rustType.EffectiveKind == "struct"
                        && rustType.OrderedPublicFields.Count > 0;
                    foreach (IMethodSymbol ctor in ctors)
                    {
                        if (canMatchStructLiteral && ConstructorMatchesStructFields(ctor, rustType.OrderedPublicFields))
                        {
                            continue;
                        }

                        report.CsMissing(
                            membersScope,
                            PrimaryLocation(ctor),
                            "constructor",
                            csType.Name + ".ctor",
                            "new"
                        );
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
                        matchedFreeItemTwins
                    );
                }

                if (!matched)
                {
                    // A plain C# method can already have claimed the Rust operation.
                    // Its Try sibling still conflicts when that operation is infallible.
                    if (
                        methodName.Length > 3
                        && methodName.StartsWith("Try", StringComparison.Ordinal)
                        && char.IsUpper(methodName[3])
                    )
                    {
                        string op = NameConventions.NormalizeIdentifierWords(methodName.Substring(3));
                        var conflict = rustType.Members.FirstOrDefault(m =>
                            m.Kind == "method" && m.Normalized == op && !m.IsFallible
                        );
                        if (conflict != null)
                        {
                            matchedRustMembers.Add(conflict.Name);
                            report.RustMissing(
                                membersScope,
                                conflict.Kind,
                                rustType.Name + "::" + conflict.Name,
                                conflict.CrateName,
                                conflict.Name
                            );
                        }
                    }
                    report.CsMissing(
                        membersScope,
                        PrimaryLocation(family[0]),
                        "method",
                        csType.Name + "." + methodName,
                        methodName
                    );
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
            if (
                method.Name.Length <= 3
                || !method.Name.StartsWith("Try", StringComparison.Ordinal)
                || !char.IsUpper(method.Name[3])
            )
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
            HashSet<string> matchedRustMembers
        )
        {
            string snake = NameConventions.ToSnakeCase(methodName);
            HashSet<string> keys = CsKeys(methodName);
            bool isOverloadFamily = family.Count > 1;

            bool hasTryOutBool = family.Any(IsTryOutBoolOverload);
            HashSet<string>? tryKeys = hasTryOutBool ? CsKeys(methodName.Substring(3)) : null;
            string? tryOpSnake = hasTryOutBool ? NameConventions.ToSnakeCase(methodName.Substring(3)) : null;

            bool matched = false;
            foreach (RustApiCatalog.RustMember rm in rustMembers)
            {
                if (rm.Matches(keys) || (isOverloadFamily && rm.Name.StartsWith(snake + "_", StringComparison.Ordinal)))
                {
                    matchedRustMembers.Add(rm.Name);
                    matched = true;
                }
                else if (
                    tryKeys != null
                    && tryOpSnake != null
                    && rm.IsFallible
                    && (
                        rm.Matches(tryKeys)
                        || (isOverloadFamily && rm.Name.StartsWith(tryOpSnake + "_", StringComparison.Ordinal))
                    )
                )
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
            Dictionary<RustApiCatalog.RustMember, string>? matchedFreeItemTwins
        )
        {
            string snake = NameConventions.ToSnakeCase(methodName);
            HashSet<string> keys = CsKeys(methodName);
            bool isOverloadFamily = family.Count > 1;

            bool hasTryOutBool = family.Any(IsTryOutBoolOverload);
            HashSet<string>? tryKeys = hasTryOutBool ? CsKeys(methodName.Substring(3)) : null;
            string? tryOpSnake = hasTryOutBool ? NameConventions.ToSnakeCase(methodName.Substring(3)) : null;

            bool matched = false;
            foreach (RustApiCatalog.RustMember item in freeItems)
            {
                if (item.Kind != "fn")
                {
                    continue;
                }

                if (
                    item.Matches(keys)
                    || (isOverloadFamily && item.Name.StartsWith(snake + "_", StringComparison.Ordinal))
                )
                {
                    matchedFreeItems.Add(item);
                    if (matchedFreeItemTwins != null && !matchedFreeItemTwins.ContainsKey(item))
                    {
                        matchedFreeItemTwins[item] = csTypeName + "." + methodName;
                    }

                    matched = true;
                }
                else if (
                    tryKeys != null
                    && tryOpSnake != null
                    && item.IsFallible
                    && (
                        item.Matches(tryKeys)
                        || (isOverloadFamily && item.Name.StartsWith(tryOpSnake + "_", StringComparison.Ordinal))
                    )
                )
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
            Dictionary<RustApiCatalog.RustMember, string>? matchedFreeItemTwins
        )
        {
            HashSet<string> keys = PropertyKeys(prop);

            bool matched = false;
            foreach (RustApiCatalog.RustMember item in freeItems)
            {
                if (item.Matches(keys))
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
            Dictionary<RustApiCatalog.RustMember, string>? matchedFreeItemTwins
        )
        {
            HashSet<string> keys = CsKeys(csName);
            bool matched = false;
            foreach (RustApiCatalog.RustMember item in freeItems)
            {
                if (item.Kind == "const" && item.Matches(keys))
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
            HashSet<string> matchedRustVariants
        )
        {
            if (rustType.EffectiveKind != "data_enum")
            {
                return false;
            }

            RustApiCatalog.RustMember? variant = rustType.Variants.FirstOrDefault(v =>
                string.Equals(v.Name, csMemberName, StringComparison.Ordinal)
            );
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
            HashSet<string> matchedRustMembers
        )
        {
            HashSet<string> keys = PropertyKeys(prop);

            bool matched = false;
            foreach (RustApiCatalog.RustMember rm in rustType.Members)
            {
                if (rm.Matches(keys, fieldOrProperty: true))
                {
                    matchedRustMembers.Add(rm.Name);
                    matched = true;
                }
            }

            return matched;
        }

        private static bool MatchFieldOrConstToRust(
            ISymbol member,
            RustApiCatalog.RustTypeInfo rustType,
            HashSet<string> matchedRustMembers
        )
        {
            HashSet<string> keys = CsKeys(member.Name);
            bool matched = false;
            foreach (RustApiCatalog.RustMember rm in rustType.Members)
            {
                if (rm.Matches(keys, fieldOrProperty: member is IFieldSymbol))
                {
                    matchedRustMembers.Add(rm.Name);
                    matched = true;
                }
            }

            return matched;
        }

        /// <summary>
        /// The normalized Rust names a C# member name stands for: its own words, the Rust
        /// <c>len</c> for <c>Count</c>, and the Rust <c>x</c> for <c>IsX</c>.
        /// </summary>
        private static HashSet<string> CsKeys(string csName)
        {
            var keys = new HashSet<string>(StringComparer.Ordinal) { NameConventions.NormalizeIdentifierWords(csName) };
            if (string.Equals(csName, "Count", StringComparison.Ordinal))
            {
                keys.Add("len");
            }

            if (csName.Length > 2 && csName.StartsWith("Is", StringComparison.Ordinal) && char.IsUpper(csName[2]))
            {
                keys.Add(NameConventions.NormalizeIdentifierWords(csName.Substring(2)));
            }

            return keys;
        }

        /// <summary>
        /// The keys of a C# property: its member keys, each also as a Rust getter (<c>get_x</c>,
        /// <c>is_x</c>) and, when the setter is public, as a Rust setter (<c>set_x</c>).
        /// </summary>
        private static HashSet<string> PropertyKeys(IPropertySymbol prop)
        {
            HashSet<string> keys = CsKeys(prop.Name);
            bool hasPublicSetter =
                prop.SetMethod != null && prop.SetMethod.DeclaredAccessibility == Accessibility.Public;
            foreach (string key in keys.ToList())
            {
                keys.Add("get" + key);
                keys.Add("is" + key);
                if (hasPublicSetter)
                {
                    keys.Add("set" + key);
                }
            }

            return keys;
        }

        private static bool HasNoRustTwin(ISymbol symbol)
        {
            foreach (AttributeData attribute in symbol.GetAttributes())
            {
                if (NoRustTwinReasonAnalyzer.IsNoRustTwinMarker(attribute.AttributeClass))
                {
                    return true;
                }
            }

            return false;
        }

        private static RustApiCatalog.RustTypeInfo? FindRustTwinType(
            INamedTypeSymbol csType,
            INamedTypeSymbol? assetBaseType,
            INamedTypeSymbol? exceptionBaseType,
            RustApiCatalog catalog
        )
        {
            if (catalog.TypesByName.TryGetValue(csType.Name, out RustApiCatalog.RustTypeInfo? direct))
            {
                return direct;
            }

            // Asset handle rule: <Name>Asset <-> <Name>.
            if (
                assetBaseType != null
                && DerivesFrom(csType, assetBaseType)
                && csType.Name.EndsWith("Asset", StringComparison.Ordinal)
            )
            {
                string stripped = csType.Name.Substring(0, csType.Name.Length - "Asset".Length);
                if (catalog.TypesByName.TryGetValue(stripped, out RustApiCatalog.RustTypeInfo? assetTwin))
                {
                    return assetTwin;
                }
            }

            // C# interface I<Trait> <-> Rust trait <Trait>.
            if (csType.TypeKind == TypeKind.Interface && IsInterfacePrefixed(csType.Name))
            {
                string traitName = csType.Name.Substring(1);
                if (
                    catalog.TypesByName.TryGetValue(traitName, out RustApiCatalog.RustTypeInfo? traitTwin)
                    && traitTwin.EffectiveKind == "trait"
                )
                {
                    return traitTwin;
                }
            }

            // C# <X>Exception <-> Rust <X>Error (same subject only).
            if (
                exceptionBaseType != null
                && DerivesFrom(csType, exceptionBaseType)
                && csType.Name.EndsWith("Exception", StringComparison.Ordinal)
                && csType.Name.Length > "Exception".Length
            )
            {
                string subject = csType.Name.Substring(0, csType.Name.Length - "Exception".Length);
                if (catalog.TypesByName.TryGetValue(subject + "Error", out RustApiCatalog.RustTypeInfo? errorTwin))
                {
                    return errorTwin;
                }
            }

            return null;
        }

        private static bool IsInterfacePrefixed(string name)
        {
            return name.Length > 1 && name[0] == 'I' && char.IsUpper(name[1]);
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
            if (type.DeclaredAccessibility != Accessibility.Public || type.IsImplicitlyDeclared || HasNoRustTwin(type))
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
