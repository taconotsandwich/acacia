using System.Text;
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
        /// The one spelling every type id hashes: fully qualified without <c>global::</c>,
        /// special types by CLR name, nested types joined with <c>.</c>, generic arguments
        /// spelled the same way and separated by <c>,</c> without spaces, arrays as
        /// <c>System.Int32[]</c>: <c>Game.Pair&lt;System.Int32,System.String&gt;</c>,
        /// <c>Game.Outer.Inner</c>. A global-namespace type is its bare name.
        /// </summary>
        internal static string CanonicalName(this ITypeSymbol type)
        {
            var builder = new StringBuilder();
            AppendCanonicalName(builder, type);
            return builder.ToString();
        }

        /// <summary>The type id of <paramref name="canonicalName"/>: xxh64, seed 0, of its UTF-8 bytes.</summary>
        internal static ulong TypeId(string canonicalName) => XxHash64.HashUtf8(canonicalName);

        private static void AppendCanonicalName(StringBuilder builder, ITypeSymbol type)
        {
            switch (type)
            {
                case IArrayTypeSymbol array:
                    AppendCanonicalName(builder, array.ElementType);
                    builder.Append('[').Append(',', array.Rank - 1).Append(']');
                    return;
                case IPointerTypeSymbol pointer:
                    AppendCanonicalName(builder, pointer.PointedAtType);
                    builder.Append('*');
                    return;
                case INamedTypeSymbol named:
                    if (named.ContainingType != null)
                    {
                        AppendCanonicalName(builder, named.ContainingType);
                        builder.Append('.');
                    }
                    else
                    {
                        AppendNamespace(builder, named.ContainingNamespace);
                    }
                    builder.Append(named.Name);
                    if (named.TypeArguments.Length > 0)
                    {
                        builder.Append('<');
                        for (int i = 0; i < named.TypeArguments.Length; i++)
                        {
                            if (i > 0)
                                builder.Append(',');
                            AppendCanonicalName(builder, named.TypeArguments[i]);
                        }
                        builder.Append('>');
                    }
                    return;
                default:
                    builder.Append(type.Name);
                    return;
            }
        }

        private static void AppendNamespace(StringBuilder builder, INamespaceSymbol? ns)
        {
            if (ns == null || ns.IsGlobalNamespace)
                return;
            AppendNamespace(builder, ns.ContainingNamespace);
            builder.Append(ns.Name).Append('.');
        }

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

        /// <summary>
        /// True when code generated into <paramref name="compilation"/> can write
        /// <c>new T()</c>: a struct always can; a class needs a parameterless constructor
        /// accessible from the compilation's assembly, which for a type from another
        /// assembly means a public one. Abstractness is the caller's check.
        /// </summary>
        internal static bool HasCallableParameterlessConstructor(INamedTypeSymbol type, Compilation compilation)
        {
            if (type.IsValueType)
                return true;
            foreach (IMethodSymbol constructor in type.InstanceConstructors)
            {
                if (constructor.Parameters.Length == 0 &&
                    compilation.IsSymbolAccessibleWithin(constructor, compilation.Assembly))
                {
                    return true;
                }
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
