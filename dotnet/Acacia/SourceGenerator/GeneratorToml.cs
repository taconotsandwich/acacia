using System;
using System.Globalization;

namespace Acacia.SourceGenerator
{
    internal static partial class GeneratorToml
    {
        internal static bool TryReadStringAssignment(string line, string key, out string? value)
        {
            value = null;
            int equals = line.IndexOf('=');
            if (equals < 0 || line.Substring(0, equals).Trim() != key)
            {
                return false;
            }

            int firstQuote = line.IndexOf('"', equals + 1);
            int lastQuote = line.LastIndexOf('"');
            if (firstQuote < 0 || lastQuote <= firstQuote)
            {
                return false;
            }

            value = line.Substring(firstQuote + 1, lastQuote - firstQuote - 1);
            return true;
        }

        /// <summary>
        /// Reads a bare TOML integer assignment (`key = 42`), tolerating a trailing
        /// comment and the digit separators TOML permits (`1_000`).
        /// </summary>
        internal static bool TryReadIntegerAssignment(string line, string key, out long value)
        {
            value = 0;
            int equals = line.IndexOf('=');
            if (equals < 0 || line.Substring(0, equals).Trim() != key)
            {
                return false;
            }

            string raw = line.Substring(equals + 1);
            int comment = raw.IndexOf('#');
            if (comment >= 0)
            {
                raw = raw.Substring(0, comment);
            }
            raw = raw.Trim().Replace("_", string.Empty);
            return raw.Length > 0
                && long.TryParse(
                    raw,
                    NumberStyles.AllowLeadingSign,
                    CultureInfo.InvariantCulture,
                    out value);
        }

        /// <summary>
        /// Reads a TOML boolean assignment (`key = true`), tolerating a trailing comment.
        /// </summary>
        internal static bool TryReadBoolAssignment(string line, string key, out bool value)
        {
            value = false;
            int equals = line.IndexOf('=');
            if (equals < 0 || line.Substring(0, equals).Trim() != key)
            {
                return false;
            }

            string raw = line.Substring(equals + 1);
            int comment = raw.IndexOf('#');
            if (comment >= 0)
            {
                raw = raw.Substring(0, comment);
            }
            switch (raw.Trim())
            {
                case "true":
                    value = true;
                    return true;
                case "false":
                    return true;
                default:
                    return false;
            }
        }

        /// <summary>
        /// Recognises a TOML table header. <paramref name="name"/> receives the raw
        /// dotted key (`maps.player.actions`), and <paramref name="isArrayElement"/>
        /// distinguishes an array-of-tables element (`[[buses]]`) from a plain table.
        /// </summary>
        internal static bool TryReadTableHeader(string line, out string? name, out bool isArrayElement)
        {
            name = null;
            isArrayElement = false;

            string trimmed = line.Trim();
            if (trimmed.Length < 3 || trimmed[0] != '[' || trimmed[trimmed.Length - 1] != ']')
            {
                return false;
            }

            if (trimmed.StartsWith("[[", StringComparison.Ordinal))
            {
                if (trimmed.Length < 5 || !trimmed.EndsWith("]]", StringComparison.Ordinal))
                {
                    return false;
                }
                isArrayElement = true;
                name = trimmed.Substring(2, trimmed.Length - 4).Trim();
            }
            else
            {
                name = trimmed.Substring(1, trimmed.Length - 2).Trim();
            }

            return name.Length > 0;
        }
    }
}
