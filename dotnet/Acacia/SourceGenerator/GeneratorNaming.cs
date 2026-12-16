using System.Globalization;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.Diagnostics;

namespace Acacia.SourceGenerator
{
    /// <summary>Naming rules shared by the descriptor-driven binding generators.</summary>
    internal static class GeneratorNaming
    {
        /// <summary>Namespace for generated project types when the build exposes no RootNamespace.</summary>
        internal const string FallbackNamespace = "Acacia.Generated";

        /// <summary>
        /// The key a serialized field called <paramref name="name"/> is stored under in a value
        /// tree, a data asset file or an inspector manifest: the name in snake_case.
        /// </summary>
        internal static string StoredKey(string name) => Acacia.Shared.AcaciaNaming.ToSnakeCase(name);

        /// <summary>
        /// The namespace generated project types live in: the MSBuild RootNamespace
        /// (surfaced as build_property.RootNamespace through CompilerVisibleProperty),
        /// sanitized segment by segment, or <see cref="FallbackNamespace"/>.
        /// </summary>
        internal static string ProjectNamespace(AnalyzerConfigOptionsProvider options)
        {
            if (
                !options.GlobalOptions.TryGetValue("build_property.RootNamespace", out string? rootNamespace)
                || string.IsNullOrWhiteSpace(rootNamespace)
            )
            {
                return FallbackNamespace;
            }

            return SanitizeNamespace(rootNamespace) ?? FallbackNamespace;
        }

        /// <summary>
        /// <paramref name="value"/> sanitized segment by segment into a namespace,
        /// or null when nothing of it is left.
        /// </summary>
        internal static string? SanitizeNamespace(string value)
        {
            string sanitized = string.Join(
                ".",
                value.Split('.').Select(SanitizeSegment).Where(segment => segment.Length > 0)
            );
            return sanitized.Length == 0 ? null : sanitized;
        }

        internal static bool TrySplitManagedType(string fullName, out string? managedNamespace, out string? className)
        {
            int separator = fullName.LastIndexOf('.');
            managedNamespace = separator > 0 ? fullName.Substring(0, separator) : null;
            className = separator > 0 ? fullName.Substring(separator + 1) : null;
            if (managedNamespace == null || className == null || !IsIdentifier(className))
            {
                return false;
            }
            return managedNamespace.Split('.').All(IsIdentifier);
        }

        internal static string ManagedPropertyName(string name)
        {
            var result = new StringBuilder();
            bool uppercase = true;
            foreach (char character in name)
            {
                if (!char.IsLetterOrDigit(character))
                {
                    uppercase = true;
                    continue;
                }
                result.Append(uppercase ? char.ToUpperInvariant(character) : character);
                uppercase = false;
            }
            if (result.Length == 0 || char.IsDigit(result[0]))
            {
                result.Insert(0, '_');
            }
            return result.ToString();
        }

        /// <summary>
        /// The last dot-separated segment of <paramref name="fullyQualifiedName"/>, generic
        /// arguments included: <c>Game.Pair&lt;System.Int32,System.String&gt;</c> is
        /// <c>Pair&lt;System.Int32,System.String&gt;</c>.
        /// </summary>
        internal static string SimpleName(string fullyQualifiedName)
        {
            int depth = 0;
            for (int i = fullyQualifiedName.Length - 1; i >= 0; i--)
            {
                char c = fullyQualifiedName[i];
                if (c == '>')
                    depth++;
                else if (c == '<')
                    depth--;
                else if (c == '.' && depth == 0)
                    return fullyQualifiedName.Substring(i + 1);
            }
            return fullyQualifiedName;
        }

        /// <summary>
        /// <paramref name="name"/> as an identifier fragment for hint names and generated
        /// member names: letters and digits are kept and every other UTF-16 unit, <c>_</c>
        /// included, becomes <c>_</c> plus its four uppercase hex digits. Distinct names
        /// always give distinct results: <c>A.B_C</c> is <c>A_002EB_005FC</c> and
        /// <c>A_B.C</c> is <c>A_005FB_002EC</c>.
        /// </summary>
        internal static string Mangle(string name)
        {
            var result = new StringBuilder(name.Length);
            foreach (char character in name)
            {
                if (char.IsLetterOrDigit(character))
                    result.Append(character);
                else
                    result.Append('_').Append(((int)character).ToString("X4", CultureInfo.InvariantCulture));
            }
            return result.ToString();
        }

        /// <summary>The C# modifier for <paramref name="accessibility"/> with a trailing space, or empty.</summary>
        internal static string AccessibilityKeyword(Accessibility accessibility) =>
            accessibility switch
            {
                Accessibility.Public => "public ",
                Accessibility.Internal => "internal ",
                Accessibility.Private => "private ",
                Accessibility.Protected => "protected ",
                Accessibility.ProtectedOrInternal => "protected internal ",
                Accessibility.ProtectedAndInternal => "private protected ",
                _ => string.Empty,
            };

        internal static bool IsIdentifier(string value) =>
            value.Length > 0
            && (char.IsLetter(value[0]) || value[0] == '_')
            && value.Skip(1).All(character => char.IsLetterOrDigit(character) || character == '_')
            && SyntaxFacts.GetKeywordKind(value) == SyntaxKind.None
            && SyntaxFacts.GetContextualKeywordKind(value) == SyntaxKind.None;

        private static string SanitizeSegment(string segment)
        {
            var result = new StringBuilder();
            foreach (char character in segment)
            {
                if (char.IsLetterOrDigit(character) || character == '_')
                {
                    result.Append(character);
                }
            }
            if (result.Length == 0)
            {
                return string.Empty;
            }
            if (char.IsDigit(result[0]))
            {
                result.Insert(0, '_');
            }
            string value = result.ToString();
            return IsIdentifier(value) ? value : "_" + value;
        }
    }
}
