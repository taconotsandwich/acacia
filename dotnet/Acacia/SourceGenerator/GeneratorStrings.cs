using System.Collections.Generic;
using System.Globalization;
using System.Text;
using Microsoft.CodeAnalysis.CSharp;

namespace Acacia.SourceGenerator
{
    /// <summary>
    /// The one escaper for each target the generators write strings into: C# literals,
    /// JSON strings and XML doc text.
    /// </summary>
    internal static class GeneratorStrings
    {
        /// <summary>
        /// A double-quoted C# string literal of <paramref name="value"/> as Roslyn formats it,
        /// or <c>null</c>. Control characters, line and paragraph separators and lone
        /// surrogates are escaped, so any text stays one regular literal.
        /// </summary>
        internal static string Quote(string? value) =>
            value == null ? "null" : SymbolDisplay.FormatLiteral(value, true);

        /// <summary>A single-quoted C# character literal of <paramref name="value"/> as Roslyn formats it.</summary>
        internal static string Quote(char value) => SymbolDisplay.FormatLiteral(value, true);

        /// <summary>
        /// <see cref="Quote(string)"/> without its double quotes, for text placed inside a
        /// longer C# string literal.
        /// </summary>
        internal static string LiteralBody(string value)
        {
            string quoted = Quote(value);
            return quoted.Substring(1, quoted.Length - 2);
        }

        /// <summary>
        /// A JSON string of <paramref name="value"/>. Backslash and double quote are escaped,
        /// newline, carriage return and tab use their short escapes, and every other control
        /// character (C0, DEL and C1) is written as <c>\uXXXX</c>.
        /// </summary>
        internal static string JsonString(string value)
        {
            var sb = new StringBuilder(value.Length + 2);
            sb.Append('"');
            foreach (char ch in value)
            {
                switch (ch)
                {
                    case '\\':
                        sb.Append("\\\\");
                        break;
                    case '"':
                        sb.Append("\\\"");
                        break;
                    case '\n':
                        sb.Append("\\n");
                        break;
                    case '\r':
                        sb.Append("\\r");
                        break;
                    case '\t':
                        sb.Append("\\t");
                        break;
                    default:
                        if (char.IsControl(ch))
                            sb.Append("\\u").Append(((int)ch).ToString("x4", CultureInfo.InvariantCulture));
                        else
                            sb.Append(ch);
                        break;
                }
            }
            sb.Append('"');
            return sb.ToString();
        }

        /// <summary>A JSON array of <paramref name="values"/> as <see cref="JsonString"/> strings.</summary>
        internal static string JsonStringArray(IEnumerable<string> values)
        {
            var sb = new StringBuilder();
            sb.Append('[');
            bool first = true;
            foreach (string value in values)
            {
                if (!first)
                    sb.Append(',');
                sb.Append(JsonString(value));
                first = false;
            }
            sb.Append(']');
            return sb.ToString();
        }

        /// <summary>
        /// <paramref name="value"/> with <c>&amp;</c>, <c>&lt;</c> and <c>&gt;</c> escaped for XML text.
        /// </summary>
        internal static string EscapeXml(string value) =>
            value.Replace("&", "&amp;").Replace("<", "&lt;").Replace(">", "&gt;");
    }
}
