using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    /// <summary>Type identity and type display names shared by the generators.</summary>
    internal static class GeneratorTypes
    {
        /// <summary>
        /// CLR spelling: <c>global::System.Single</c> rather than the <c>float</c> keyword
        /// that <see cref="SymbolDisplayFormat.FullyQualifiedFormat"/> prints, for lookups
        /// keyed by CLR type name.
        /// </summary>
        internal static readonly SymbolDisplayFormat ClrTypeFormat = new SymbolDisplayFormat(
            globalNamespaceStyle: SymbolDisplayGlobalNamespaceStyle.Included,
            typeQualificationStyle: SymbolDisplayTypeQualificationStyle.NameAndContainingTypesAndNamespaces,
            genericsOptions: SymbolDisplayGenericsOptions.IncludeTypeParameters);

        /// <summary>
        /// The CLR name without <c>global::</c>: <c>System.Single</c>,
        /// <c>System.Collections.Generic.List&lt;T&gt;</c>.
        /// </summary>
        internal static string ClrName(this ISymbol symbol) =>
            symbol.ToDisplayString(ClrTypeFormat).Replace("global::", string.Empty);

        /// <summary>
        /// The C# name without <c>global::</c>, keeping keyword aliases:
        /// <c>float</c>, <c>System.Collections.Generic.List&lt;int&gt;</c>.
        /// </summary>
        internal static string FullName(this ISymbol symbol) =>
            symbol.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat).Replace("global::", string.Empty);

        /// <summary>
        /// True when <paramref name="symbol"/> is the type <paramref name="name"/> declared in
        /// <paramref name="containingNamespace"/> by the Acacia.Engine assembly, so a user type
        /// that reuses the name does not match.
        /// </summary>
        internal static bool IsEngineType(INamedTypeSymbol? symbol, string containingNamespace, string name) =>
            symbol != null &&
            symbol.Name == name &&
            symbol.ContainingNamespace?.ToDisplayString() == containingNamespace &&
            symbol.ContainingAssembly?.Name == "Acacia.Engine";

        /// <summary>True when <paramref name="symbol"/> is <c>Acacia.Engine.</c><paramref name="name"/>.</summary>
        internal static bool IsExactEngineType(INamedTypeSymbol? symbol, string name) =>
            IsEngineType(symbol, "Acacia.Engine", name);

        /// <summary>True when <paramref name="symbol"/> is <c>System.</c><paramref name="name"/> from a core library.</summary>
        internal static bool IsExactSystemType(INamedTypeSymbol? symbol, string name)
        {
            if (symbol == null || symbol.Name != name ||
                symbol.ContainingNamespace?.ToDisplayString() != "System")
            {
                return false;
            }
            string? assembly = symbol.ContainingAssembly?.Name;
            return assembly is "System.Private.CoreLib" or "System.Runtime" or "mscorlib" or "netstandard";
        }

        /// <summary>True when a base type of <paramref name="symbol"/> is <c>Acacia.Engine.</c><paramref name="baseName"/>.</summary>
        internal static bool InheritsFrom(INamedTypeSymbol symbol, string baseName)
        {
            INamedTypeSymbol? current = symbol.BaseType;
            while (current != null)
            {
                if (IsExactEngineType(current, baseName))
                {
                    return true;
                }
                current = current.BaseType;
            }
            return false;
        }

        /// <summary>True when <paramref name="symbol"/> carries <c>[System.Serializable]</c>.</summary>
        internal static bool HasSerializableAttribute(ISymbol symbol)
        {
            foreach (AttributeData attr in symbol.GetAttributes())
            {
                if (IsExactSystemType(attr.AttributeClass, "SerializableAttribute"))
                    return true;
            }
            return false;
        }

        /// <summary>True for <c>System.Collections.Generic.List&lt;T&gt;</c>, with its element type.</summary>
        internal static bool IsListType(ITypeSymbol type, out ITypeSymbol? elementType)
        {
            elementType = null;
            if (type is not INamedTypeSymbol namedType ||
                !namedType.IsGenericType ||
                namedType.TypeArguments.Length != 1)
            {
                return false;
            }

            string constructedFrom = namedType.ConstructedFrom.ClrName();
            if (constructedFrom != "System.Collections.Generic.List<T>")
                return false;

            elementType = namedType.TypeArguments[0];
            return true;
        }

        /// <summary>True for <c>System.Collections.Generic.Dictionary&lt;TKey, TValue&gt;</c>, with its key and value types.</summary>
        internal static bool IsDictionaryType(
            ITypeSymbol type,
            out ITypeSymbol? keyType,
            out ITypeSymbol? valueType)
        {
            keyType = null;
            valueType = null;
            if (type is not INamedTypeSymbol namedType ||
                !namedType.IsGenericType ||
                namedType.TypeArguments.Length != 2 ||
                namedType.ConstructedFrom.ClrName() !=
                    "System.Collections.Generic.Dictionary<TKey, TValue>")
            {
                return false;
            }

            keyType = namedType.TypeArguments[0];
            valueType = namedType.TypeArguments[1];
            return true;
        }

        /// <summary>True for <c>System.Collections.Generic.HashSet&lt;T&gt;</c>, with its element type.</summary>
        internal static bool IsHashSetType(ITypeSymbol type, out ITypeSymbol? elementType)
        {
            elementType = null;
            if (type is not INamedTypeSymbol namedType ||
                !namedType.IsGenericType ||
                namedType.TypeArguments.Length != 1 ||
                namedType.ConstructedFrom.ClrName() !=
                    "System.Collections.Generic.HashSet<T>")
            {
                return false;
            }

            elementType = namedType.TypeArguments[0];
            return true;
        }
    }
}
