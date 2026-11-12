using Microsoft.CodeAnalysis.CSharp;

namespace Acacia.SourceGenerator
{
    /// <summary>String escaping shared by the generators' emitted C# and XML docs.</summary>
    internal static class GeneratorStrings
    {
        /// <summary>
        /// <paramref name="value"/> with backslashes and double quotes escaped, for the body
        /// of a regular C# string literal.
        /// </summary>
        internal static string EscapeQuotes(string value) =>
            value.Replace("\\", "\\\\").Replace("\"", "\\\"");

        /// <summary>
        /// A double-quoted C# string literal with backslashes, double quotes, newlines,
        /// carriage returns and tabs escaped, or <c>null</c>.
        /// </summary>
        internal static string Literal(string? value) =>
            value == null
                ? "null"
                : "\"" + EscapeQuotes(value).Replace("\n", "\\n").Replace("\r", "\\r").Replace("\t", "\\t") + "\"";

        /// <summary>A double-quoted C# string literal as Roslyn formats it, or <c>null</c>.</summary>
        internal static string Quote(string? value) =>
            value == null ? "null" : SymbolDisplay.FormatLiteral(value, true);

        /// <summary><paramref name="value"/> with <c>&amp;</c>, <c>&lt;</c> and <c>&gt;</c> escaped for XML text.</summary>
        internal static string EscapeXml(string value) =>
            value.Replace("&", "&amp;").Replace("<", "&lt;").Replace(">", "&gt;");
    }
}
