using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.Linq;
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
            genericsOptions: SymbolDisplayGenericsOptions.IncludeTypeParameters
        );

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

        /// <summary>
        /// Every canonical name a stored tree may give <paramref name="type"/>: its own first,
        /// then each spelling with an old full name from <c>[FormerlyNamed]</c> in place of the
        /// current name of the type, a containing type or a type argument.
        /// </summary>
        internal static List<string> CanonicalNames(this ITypeSymbol type)
        {
            switch (type)
            {
                case IArrayTypeSymbol array:
                    string suffix = "[" + new string(',', array.Rank - 1) + "]";
                    return CanonicalNames(array.ElementType).Select(name => name + suffix).ToList();
                case INamedTypeSymbol named:
                    var heads = new List<string>();
                    if (named.ContainingType != null)
                    {
                        heads.AddRange(CanonicalNames(named.ContainingType).Select(name => name + "." + named.Name));
                    }
                    else
                    {
                        var head = new StringBuilder();
                        AppendNamespace(head, named.ContainingNamespace);
                        heads.Add(head.Append(named.Name).ToString());
                    }
                    heads.AddRange(FormerNames(named.OriginalDefinition));
                    if (named.TypeArguments.Length == 0)
                        return heads.Distinct(StringComparer.Ordinal).ToList();
                    List<List<string>> arguments = named.TypeArguments.Select(CanonicalNames).ToList();
                    var names = new List<string>();
                    foreach (string head in heads)
                        AppendArgumentNames(names, head + "<", arguments, 0);
                    return names.Distinct(StringComparer.Ordinal).ToList();
                default:
                    return new List<string> { type.CanonicalName() };
            }
        }

        private static void AppendArgumentNames(
            List<string> names,
            string prefix,
            List<List<string>> arguments,
            int index
        )
        {
            foreach (string argument in arguments[index])
            {
                if (index + 1 == arguments.Count)
                    names.Add(prefix + argument + ">");
                else
                    AppendArgumentNames(names, prefix + argument + ",", arguments, index + 1);
            }
        }

        /// <summary>
        /// The non-empty names <c>[FormerlyNamed]</c> lists on <paramref name="symbol"/>, in order; empty without it.
        /// </summary>
        internal static string[] FormerNames(ISymbol symbol)
        {
            foreach (AttributeData attribute in symbol.GetAttributes())
            {
                if (
                    !IsExactEngineType(attribute.AttributeClass, "FormerlyNamedAttribute")
                    || attribute.ConstructorArguments.Length != 1
                    || attribute.ConstructorArguments[0].Kind != TypedConstantKind.Array
                )
                {
                    continue;
                }
                return attribute
                    .ConstructorArguments[0]
                    .Values.Select(value => value.Value as string)
                    .Where(name => !string.IsNullOrEmpty(name))
                    .Select(name => name!)
                    .ToArray();
            }
            return Array.Empty<string>();
        }

        internal const int DefaultTreeVersion = 0;

        /// <summary>The explicit version of the type or the default when none is declared.</summary>
        internal static int VersionOf(INamedTypeSymbol type)
        {
            foreach (AttributeData attribute in type.OriginalDefinition.GetAttributes())
            {
                if (
                    IsExactEngineType(attribute.AttributeClass, "VersionAttribute")
                    && attribute.ConstructorArguments.Length == 1
                    && attribute.ConstructorArguments[0].Value is int version
                )
                {
                    return version;
                }
            }
            return DefaultTreeVersion;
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
        /// <paramref name="containingNamespace"/> by the assembly <paramref name="assemblyName"/>,
        /// so a type from another assembly that reuses the name does not match.
        /// </summary>
        internal static bool IsDefinedType(
            INamedTypeSymbol? symbol,
            string assemblyName,
            string containingNamespace,
            string name
        ) =>
            symbol != null
            && symbol.Name == name
            && symbol.ContainingNamespace?.ToDisplayString() == containingNamespace
            && symbol.ContainingAssembly?.Name == assemblyName;

        /// <summary>
        /// True when <paramref name="symbol"/> is the type <paramref name="name"/> declared in
        /// <paramref name="containingNamespace"/> by the Acacia.Engine assembly.
        /// </summary>
        internal static bool IsEngineType(INamedTypeSymbol? symbol, string containingNamespace, string name) =>
            IsDefinedType(symbol, "Acacia.Engine", containingNamespace, name);

        /// <summary>True when <paramref name="symbol"/> is <c>Acacia.Engine.</c><paramref name="name"/>.</summary>
        internal static bool IsExactEngineType(INamedTypeSymbol? symbol, string name) =>
            IsEngineType(symbol, "Acacia.Engine", name);

        /// <summary>
        /// True when <paramref name="symbol"/> is the type <paramref name="name"/> declared in
        /// <paramref name="containingNamespace"/> by a framework core library: the runtime's
        /// own or one of the reference assemblies that define its types.
        /// </summary>
        internal static bool IsCoreLibraryType(INamedTypeSymbol? symbol, string containingNamespace, string name)
        {
            if (
                symbol == null
                || symbol.Name != name
                || symbol.ContainingNamespace?.ToDisplayString() != containingNamespace
            )
            {
                return false;
            }
            string? assembly = symbol.ContainingAssembly?.Name;
            return assembly
                is "System.Private.CoreLib"
                    or "System.Runtime"
                    or "System.Collections"
                    or "System.Numerics.Vectors"
                    or "mscorlib"
                    or "netstandard";
        }

        /// <summary>
        /// True when <paramref name="symbol"/> is <c>System.</c><paramref name="name"/> from a core library.
        /// </summary>
        internal static bool IsExactSystemType(INamedTypeSymbol? symbol, string name) =>
            IsCoreLibraryType(symbol, "System", name);

        /// <summary>True when a base type of <paramref name="symbol"/> satisfies <paramref name="isBase"/>.</summary>
        internal static bool InheritsFrom(INamedTypeSymbol symbol, Func<INamedTypeSymbol, bool> isBase)
        {
            for (INamedTypeSymbol? current = symbol.BaseType; current != null; current = current.BaseType)
            {
                if (isBase(current))
                    return true;
            }
            return false;
        }

        /// <summary>
        /// True when a base type of <paramref name="symbol"/> is <c>Acacia.Engine.</c><paramref name="baseName"/>.
        /// </summary>
        internal static bool InheritsFrom(INamedTypeSymbol symbol, string baseName) =>
            InheritsFrom(symbol, current => IsExactEngineType(current, baseName));

        /// <summary>
        /// True when <paramref name="symbol"/> carries an attribute whose class satisfies
        /// <paramref name="isAttribute"/>.
        /// </summary>
        internal static bool HasAttribute(ISymbol symbol, Func<INamedTypeSymbol?, bool> isAttribute)
        {
            foreach (AttributeData attribute in symbol.GetAttributes())
            {
                if (isAttribute(attribute.AttributeClass))
                    return true;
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
                if (
                    constructor.Parameters.Length == 0
                    && compilation.IsSymbolAccessibleWithin(constructor, compilation.Assembly)
                )
                {
                    return true;
                }
            }
            return false;
        }

        /// <summary>
        /// True when <paramref name="symbol"/> is a type marked <c>[System.Serializable]</c>. On a
        /// type from a referenced image the attribute survives only as a metadata flag, which
        /// <see cref="ISymbol.GetAttributes"/> does not return, so the flag decides. Framework
        /// types do not count: their flag is the runtime's, not an opt-in to engine serialization.
        /// </summary>
        internal static bool HasSerializableAttribute(ISymbol symbol) =>
            symbol is INamedTypeSymbol type
                ? type.IsSerializable && !IsFrameworkAssembly(type.ContainingAssembly)
                : HasAttribute(symbol, attribute => IsExactSystemType(attribute, "SerializableAttribute"));

        /// <summary>
        /// True when <paramref name="assembly"/> ships with .NET: it is signed with one of the
        /// framework's public key tokens.
        /// </summary>
        internal static bool IsFrameworkAssembly(IAssemblySymbol? assembly)
        {
            ImmutableArray<byte> token = assembly?.Identity.PublicKeyToken ?? default;
            if (token.IsDefaultOrEmpty)
                return false;
            var hex = new StringBuilder(token.Length * 2);
            foreach (byte value in token)
                hex.Append(value.ToString("x2", System.Globalization.CultureInfo.InvariantCulture));
            return Array.IndexOf(FrameworkPublicKeyTokens, hex.ToString()) >= 0;
        }

        private static readonly string[] FrameworkPublicKeyTokens =
        {
            "b77a5c561934e089",
            "b03f5f7f11d50a3a",
            "7cec85d7bea7798e",
            "cc7b13ffcd2ddd51",
            "31bf3856ad364e35",
            "adb9793829ddae60",
        };

        /// <summary>True for <c>System.Collections.Generic.List&lt;T&gt;</c>, with its element type.</summary>
        internal static bool IsListType(ITypeSymbol type, out ITypeSymbol? elementType)
        {
            INamedTypeSymbol? list = CoreCollection(type, "List", 1);
            elementType = list?.TypeArguments[0];
            return list != null;
        }

        /// <summary>
        /// True for <c>System.Collections.Generic.Dictionary&lt;TKey, TValue&gt;</c>, with its key and value types.
        /// </summary>
        internal static bool IsDictionaryType(ITypeSymbol type, out ITypeSymbol? keyType, out ITypeSymbol? valueType)
        {
            INamedTypeSymbol? dictionary = CoreCollection(type, "Dictionary", 2);
            keyType = dictionary?.TypeArguments[0];
            valueType = dictionary?.TypeArguments[1];
            return dictionary != null;
        }

        /// <summary>True for <c>System.Collections.Generic.HashSet&lt;T&gt;</c>, with its element type.</summary>
        internal static bool IsHashSetType(ITypeSymbol type, out ITypeSymbol? elementType)
        {
            INamedTypeSymbol? set = CoreCollection(type, "HashSet", 1);
            elementType = set?.TypeArguments[0];
            return set != null;
        }

        private static INamedTypeSymbol? CoreCollection(ITypeSymbol type, string name, int arity) =>
            type is INamedTypeSymbol named
            && named.IsGenericType
            && named.TypeArguments.Length == arity
            && IsCoreLibraryType(named.OriginalDefinition, "System.Collections.Generic", name)
                ? named
                : null;
    }
}
