using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.Analyzers
{
    public sealed partial class TwinCheckAnalyzer
    {
        private static bool IsImplicitPublicDefaultConstructor(ISymbol member, INamedTypeSymbol csType)
        {
            return member is IMethodSymbol implicitMethod
                && implicitMethod.MethodKind == MethodKind.Constructor
                && implicitMethod.DeclaredAccessibility == Accessibility.Public
                && implicitMethod.Parameters.Length == 0
                && !csType.IsAbstract
                && !csType.IsStatic
                && csType.TypeKind != TypeKind.Interface;
        }

        private static bool IsProtectedVirtualHook(ISymbol member, INamedTypeSymbol csType, out IMethodSymbol method)
        {
            if (
                member.DeclaredAccessibility == Accessibility.Protected
                && !csType.IsSealed
                && !csType.IsStatic
                && csType.TypeKind == TypeKind.Class
                && member is IMethodSymbol protectedMethod
                && protectedMethod.IsVirtual
                && !protectedMethod.IsStatic
                && protectedMethod.MethodKind == MethodKind.Ordinary
                && !IsLanguageObjectMethod(protectedMethod)
                && !HasNoRustTwin(protectedMethod)
            )
            {
                method = protectedMethod;
                return true;
            }

            method = null!;
            return false;
        }

        private static void MatchImplicitDefaultConstructor(
            IMethodSymbol implicitDefaultCtor,
            INamedTypeSymbol csType,
            RustApiCatalog.RustTypeInfo rustType,
            HashSet<RustApiCatalog.RustMember> matchedRustMembers
        )
        {
            if (!rustType.HasNewMethod)
            {
                return;
            }

            bool isObjectInitializer =
                rustType.OrderedPublicFields.Count > 0
                && ConstructorIsObjectInitializerLiteral(implicitDefaultCtor, csType, rustType.OrderedPublicFields);
            if (!isObjectInitializer && !HasNoPublicInstanceDataMembers(csType))
            {
                return;
            }

            foreach (RustApiCatalog.RustMember rm in rustType.Members)
            {
                if (rm.Kind == "method" && string.Equals(rm.Name, "new", StringComparison.Ordinal))
                {
                    matchedRustMembers.Add(rm);
                }
            }
        }

        private static bool HasNoPublicInstanceDataMembers(INamedTypeSymbol csType)
        {
            foreach (ISymbol member in csType.GetMembers())
            {
                if (
                    member.IsImplicitlyDeclared
                    || member.DeclaredAccessibility != Accessibility.Public
                    || member.IsStatic
                )
                {
                    continue;
                }

                if (member is IPropertySymbol || member is IFieldSymbol)
                {
                    return false;
                }
            }

            return true;
        }

        private static bool MatchEventToSubscribeUnsubscribe(
            IEventSymbol evt,
            RustApiCatalog.RustTypeInfo rustType,
            HashSet<RustApiCatalog.RustMember> matchedRustMembers
        )
        {
            RustApiCatalog.RustMember? subscribe = null;
            RustApiCatalog.RustMember? unsubscribe = null;
            foreach (RustApiCatalog.RustMember rm in rustType.Members)
            {
                if (rm.Kind != "method" || !rm.AgreesWith(evt.IsStatic, evt.ContainingType.IsStatic))
                {
                    continue;
                }

                if (string.Equals(rm.Name, "subscribe", StringComparison.Ordinal))
                {
                    subscribe = rm;
                }
                else if (string.Equals(rm.Name, "unsubscribe", StringComparison.Ordinal))
                {
                    unsubscribe = rm;
                }
            }

            if (subscribe == null || unsubscribe == null)
            {
                return false;
            }

            matchedRustMembers.Add(subscribe);
            matchedRustMembers.Add(unsubscribe);
            return true;
        }

        private static void MatchDowncastHelpers(
            INamedTypeSymbol csType,
            RustApiCatalog.RustTypeInfo rustType,
            Dictionary<INamedTypeSymbol, List<INamedTypeSymbol>> derivedTypesByBase,
            HashSet<RustApiCatalog.RustMember> matchedRustMembers
        )
        {
            if (
                !derivedTypesByBase.TryGetValue(csType, out List<INamedTypeSymbol>? subclasses)
                || subclasses.Count == 0
            )
            {
                return;
            }

            string baseNorm = NameConventions.NormalizeIdentifierWords(csType.Name);
            string baseLastWord = LastIdentifierWord(csType.Name);
            var subNames = new HashSet<string>(
                subclasses.Select(sub => NameConventions.NormalizeIdentifierWords(sub.Name)),
                StringComparer.Ordinal
            );

            foreach (RustApiCatalog.RustMember rm in rustType.Members)
            {
                if (
                    rm.Kind != "method"
                    || rm.IsAssociated != false
                    || rm.Name.Length <= 3
                    || !rm.Name.StartsWith("as_", StringComparison.Ordinal)
                )
                {
                    continue;
                }

                string suffixNorm = NameConventions.NormalizeIdentifierWords(rm.Name.Substring(3));
                if (
                    subNames.Contains(suffixNorm)
                    || subNames.Contains(suffixNorm + baseNorm)
                    || (baseLastWord.Length > 0 && subNames.Contains(suffixNorm + baseLastWord))
                )
                {
                    matchedRustMembers.Add(rm);
                }
            }
        }

        private static string LastIdentifierWord(string name)
        {
            string snake = NameConventions.ToSnakeCase(name);
            int idx = snake.LastIndexOf('_');
            return idx >= 0 ? snake.Substring(idx + 1) : snake;
        }

        private static bool IsMathematicsGlamTwin(INamedTypeSymbol csType, RustApiCatalog.RustTypeInfo rustType)
        {
            return string.Equals(rustType.CrateName, "glam", StringComparison.Ordinal)
                && string.Equals(
                    csType.ContainingNamespace?.ToDisplayString(),
                    "Acacia.Engine.Mathematics",
                    StringComparison.Ordinal
                );
        }

        /// <summary>
        /// A C# class that derives from the twin of a Rust data enum, and is named for one of its
        /// variants with the enum's name after it (<c>BoxCollider2D</c> for <c>Collider2D::Box</c>),
        /// is that variant's twin.
        /// </summary>
        private static bool MatchUnionSubclass(
            INamedTypeSymbol csType,
            RustApiCatalog catalog,
            Dictionary<string, HashSet<string>> rustMatchedVariants
        )
        {
            INamedTypeSymbol? baseType = csType.BaseType;
            if (
                baseType == null
                || !catalog.TypesByName.TryGetValue(baseType.Name, out RustApiCatalog.RustTypeInfo? rustEnum)
                || rustEnum.EffectiveKind != "data_enum"
            )
            {
                return false;
            }

            RustApiCatalog.RustMember? variant = rustEnum.Variants.FirstOrDefault(v =>
                NamesVariantOfUnion(csType.Name, baseType.Name, v.Name, prefixOnly: true)
            );
            if (variant == null)
            {
                return false;
            }

            if (!rustMatchedVariants.TryGetValue(rustEnum.Name, out HashSet<string>? matched))
            {
                matched = new HashSet<string>(StringComparer.Ordinal);
                rustMatchedVariants[rustEnum.Name] = matched;
            }

            matched.Add(variant.Name);
            return true;
        }

        /// <summary>
        /// Whether <paramref name="caseName"/> is the union's name with the variant's words put in
        /// front of it (<paramref name="prefixOnly"/>) or at any word boundary of it.
        /// </summary>
        private static bool NamesVariantOfUnion(string caseName, string unionName, string variantName, bool prefixOnly)
        {
            string caseNorm = NameConventions.NormalizeIdentifierWords(caseName);
            string variantNorm = NameConventions.NormalizeIdentifierWords(variantName);
            for (int i = 0; i < unionName.Length; i++)
            {
                bool boundary = i == 0 || (char.IsUpper(unionName[i]) && !char.IsUpper(unionName[i - 1]));
                if (!boundary || (prefixOnly && i > 0))
                {
                    continue;
                }

                string candidate =
                    NameConventions.NormalizeIdentifierWords(unionName.Substring(0, i))
                    + variantNorm
                    + NameConventions.NormalizeIdentifierWords(unionName.Substring(i));
                if (string.Equals(candidate, caseNorm, StringComparison.Ordinal))
                {
                    return true;
                }
            }

            return false;
        }
    }
}
