using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.Analyzers
{
    public sealed partial class TwinCheckAnalyzer
    {
        /// <summary>The shape a C# member needs for a convention row to pair it.</summary>
        private enum ConventionShape
        {
            /// <summary>A static property or field whose type is the twin type itself.</summary>
            StaticOfTwinType,

            /// <summary>An instance <c>bool</c> property.</summary>
            InstanceBool,

            /// <summary>An instance property or field.</summary>
            Instance,
        }

        /// <summary>
        /// A convention under which a Rust member and a C# member of twin types are one item though
        /// their names differ. <c>{}</c> in both forms stands for the same words, each in its
        /// language's case, with the C# words of <see cref="RustShortWords"/> written the Rust way.
        /// </summary>
        private sealed class TwinConvention
        {
            public TwinConvention(
                string rustForm,
                string rustKind,
                string csForm,
                ConventionShape csShape,
                bool inverted = false
            )
            {
                RustForm = rustForm;
                RustKind = rustKind;
                CSharpForm = csForm;
                CSharpShape = csShape;
                Inverted = inverted;
            }

            public string RustForm { get; }

            /// <summary>The Rust member kind of the form: <c>const</c> or <c>method</c>.</summary>
            public string RustKind { get; }

            public string CSharpForm { get; }

            public ConventionShape CSharpShape { get; }

            /// <summary>
            /// Whether the C# member tests for the opposite of the Rust one: the Rust sentinel
            /// <c>INVALID</c> is the C# value whose <c>IsValid</c> is false.
            /// </summary>
            public bool Inverted { get; }

            /// <summary>The Rust name this row gives a C# member name, or null when the row does not apply.</summary>
            public string? RustNameFor(string csName)
            {
                int hole = CSharpForm.IndexOf("{}", StringComparison.Ordinal);
                if (hole < 0)
                {
                    return string.Equals(csName, CSharpForm, StringComparison.Ordinal) ? RustForm : null;
                }

                string prefix = CSharpForm.Substring(0, hole);
                string suffix = CSharpForm.Substring(hole + 2);
                int wordsLength = csName.Length - prefix.Length - suffix.Length;
                if (
                    wordsLength <= 0
                    || !csName.StartsWith(prefix, StringComparison.Ordinal)
                    || !csName.EndsWith(suffix, StringComparison.Ordinal)
                    || !char.IsUpper(csName[prefix.Length])
                )
                {
                    return null;
                }

                return RustForm.Replace("{}", RustSpelling(csName.Substring(prefix.Length, wordsLength)));
            }
        }

        /// <summary>
        /// The naming conventions that pair a Rust member with a differently named C# member of the
        /// twin type. A row pairs only when the C# member has the row's form and shape and the Rust
        /// type has a member of the row's form and kind, so a missing form stays a warning.
        /// <c>identity()</c> and <c>empty()</c> need no row: they pair with a static
        /// <c>Identity</c> or <c>Empty</c> by name.
        /// </summary>
        private static readonly TwinConvention[] Conventions =
        {
            // A uuid's nil value is Guid.Empty in C#.
            new TwinConvention("NIL", "const", "Empty", ConventionShape.StaticOfTwinType),
            new TwinConvention("nil", "method", "Empty", ConventionShape.StaticOfTwinType),
            new TwinConvention("is_nil", "method", "IsEmpty", ConventionShape.InstanceBool),
            // A Rust sentinel is the C# default value, which IsValid tells apart.
            new TwinConvention("INVALID", "const", "IsValid", ConventionShape.InstanceBool, inverted: true),
            // A Rust view accessor is a C# value property.
            new TwinConvention("as_{}", "method", "{}Value", ConventionShape.Instance),
        };

        /// <summary>
        /// C# words that Rust names shorten, inside any member name: C# <c>Vector3Value</c> is Rust
        /// <c>as_vec3</c>, and the factory <c>Vector3</c> is Rust <c>vec3</c>.
        /// </summary>
        private static readonly Dictionary<string, string> RustShortWords = new Dictionary<string, string>(
            StringComparer.Ordinal
        )
        {
            { "vector2", "vec2" },
            { "vector3", "vec3" },
            { "vector4", "vec4" },
            { "quaternion", "quat" },
        };

        /// <summary>A C# name in Rust snake case, with each word of <see cref="RustShortWords"/> shortened.</summary>
        private static string RustSpelling(string csName)
        {
            return string.Join(
                "_",
                NameConventions
                    .ToSnakeCase(csName)
                    .Split(new[] { '_' }, StringSplitOptions.RemoveEmptyEntries)
                    .Select(word => RustShortWords.TryGetValue(word, out string? rust) ? rust : word)
            );
        }

        /// <summary>
        /// Pairs a C# property or field with every Rust member of the twin type that a convention
        /// row names for it.
        /// </summary>
        private static bool MatchConventionsToRust(
            ISymbol csMember,
            INamedTypeSymbol csType,
            RustApiCatalog.RustTypeInfo rustType,
            HashSet<RustApiCatalog.RustMember> matchedRustMembers
        )
        {
            bool matched = false;
            foreach (TwinConvention row in Conventions)
            {
                string? rustName = row.RustNameFor(csMember.Name);
                if (rustName == null || !HasConventionShape(csMember, csType, row.CSharpShape))
                {
                    continue;
                }

                string normalized = NameConventions.NormalizeIdentifierWords(rustName);
                foreach (RustApiCatalog.RustMember rm in rustType.Members)
                {
                    if (
                        string.Equals(rm.Kind, row.RustKind, StringComparison.Ordinal)
                        && string.Equals(rm.Normalized, normalized, StringComparison.Ordinal)
                    )
                    {
                        matchedRustMembers.Add(rm);
                        matched = true;
                    }
                }
            }

            return matched;
        }

        private static bool HasConventionShape(ISymbol member, INamedTypeSymbol csType, ConventionShape shape)
        {
            ITypeSymbol? type = member switch
            {
                IPropertySymbol prop when !prop.IsIndexer => prop.Type,
                IFieldSymbol field => field.Type,
                _ => null,
            };
            if (type == null)
            {
                return false;
            }

            switch (shape)
            {
                case ConventionShape.StaticOfTwinType:
                    return member.IsStatic
                        && SymbolEqualityComparer.Default.Equals(type.OriginalDefinition, csType.OriginalDefinition);
                case ConventionShape.InstanceBool:
                    return !member.IsStatic
                        && member is IPropertySymbol
                        && type.SpecialType == SpecialType.System_Boolean;
                default:
                    return !member.IsStatic;
            }
        }
    }
}
