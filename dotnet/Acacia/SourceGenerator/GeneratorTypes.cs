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
    }
}
