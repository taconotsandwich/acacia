using System;
using System.Collections.Generic;
using System.Linq;

namespace Acacia.Analyzers
{
    /// <summary>
    /// Pairs names that exist on one side only in C# with names that exist on one side only in
    /// Rust when the two are plausibly the same concept spelled differently: plural against
    /// singular, an extra or missing word, or one differing word.
    /// </summary>
    internal static class NameMismatchPairer
    {
        /// <summary>
        /// Pairs only mutual, unambiguous best candidates. A shared verb or a tie cannot establish
        /// that two otherwise independent APIs are the same operation.
        /// </summary>
        /// <param name="csNames">
        /// The C# items. <c>Static</c> says whether the item belongs to its type rather than to a
        /// value, and is null when the item may pair with either.
        /// </param>
        /// <param name="rustNames">
        /// The Rust items. <c>Static</c> is true for a constant or associated function, false for a
        /// field or <c>self</c> method, and null when the item may pair with either.
        /// </param>
        /// <param name="typeScope">
        /// Whether the names are types or attributes. Those pair only on two shared words, and one
        /// name on two shapes (an interface and a struct) is a mismatch. Members of one name already
        /// met the exact rules: two that stayed apart differ in shape, such as a static and an
        /// instance member, and each is a missing twin.
        /// </param>
        public static List<(int Cs, int Rust)> Pair(
            IReadOnlyList<(string Name, string Kind, bool? Static)> csNames,
            IReadOnlyList<(string Name, string Kind, bool? Static)> rustNames,
            bool typeScope
        )
        {
            var result = new List<(int Cs, int Rust)>();
            if (csNames.Count == 0 || rustNames.Count == 0)
            {
                return result;
            }

            string[][] csWords = csNames.Select(item => Words(item.Name)).ToArray();
            string[][] rustWords = rustNames.Select(item => Words(item.Name)).ToArray();
            var csBest = new (int Score, int Index)[csWords.Length];
            var rustBest = new (int Score, int Index)[rustWords.Length];
            for (int c = 0; c < csWords.Length; c++)
            {
                for (int r = 0; r < rustWords.Length; r++)
                {
                    if (!Comparable(csNames[c], rustNames[r], rustWords[r]))
                    {
                        continue;
                    }
                    int score = Score(csWords[c], rustWords[r], typeScope);
                    if (score > 0)
                    {
                        Consider(ref csBest[c], score, r);
                        Consider(ref rustBest[r], score, c);
                    }
                }
            }

            for (int c = 0; c < csBest.Length; c++)
            {
                int r = csBest[c].Index;
                if (csBest[c].Score > 0 && r >= 0 && rustBest[r].Index == c)
                {
                    result.Add((c, r));
                }
            }

            return result;
        }

        private static bool Comparable(
            (string Name, string Kind, bool? Static) cs,
            (string Name, string Kind, bool? Static) rust,
            string[] rustWords
        )
        {
            // A member of the type and a member of a value are different items, however close
            // their names: a Rust associated function never renames a C# instance property.
            if (cs.Static != null && rust.Static != null && cs.Static != rust.Static)
            {
                return false;
            }

            // After exact matches, an operation and a data field sharing a noun are
            // insufficient evidence of a rename. Properties can still name Rust getters.
            if (cs.Kind == "method" && rust.Kind is "field" or "const")
            {
                return false;
            }

            return !(
                cs.Kind is "property" or "field"
                && rust.Kind is "method" or "trait method"
                && rustWords.Length > 1
                && rustWords[0] is "clear" or "record" or "from" or "set" or "with"
            );
        }

        private static void Consider(ref (int Score, int Index) best, int score, int index)
        {
            if (score >= best.Score)
            {
                best = (score, score == best.Score ? -1 : index);
            }
        }

        private static string[] Words(string name) =>
            NameConventions.ToSnakeCase(name).Split(new[] { '_' }, StringSplitOptions.RemoveEmptyEntries);

        private static int Score(string[] left, string[] right, bool typeScope)
        {
            if (
                DimensionsConflict(left, right)
                || left.Length == 0
                || right.Length == 0
                || (!typeScope && left.SequenceEqual(right))
                || (
                    typeScope
                    && string.Equals(right.Last(), "error", StringComparison.Ordinal)
                    && !string.Equals(left.Last(), "error", StringComparison.Ordinal)
                    && !string.Equals(left.Last(), "exception", StringComparison.Ordinal)
                )
            )
            {
                return 0;
            }

            if (left[0] == "try" && left.Skip(1).SequenceEqual(right))
            {
                return 4;
            }

            if (left.Select(Singular).SequenceEqual(right.Select(Singular)))
            {
                return 3;
            }

            if (left.Length == right.Length)
            {
                if (left.Length > 1 && left.Intersect(right).Count() == left.Length)
                {
                    return 2;
                }
                if (left.Length > 1 && left.Take(left.Length - 1).SequenceEqual(right.Take(right.Length - 1)))
                {
                    if (left.Length >= 3 && typeScope)
                    {
                        return 2;
                    }
                    string a = left.Last();
                    string b = right.Last();
                    if (
                        !typeScope
                        && Math.Min(a.Length, b.Length) >= 3
                        && (a.StartsWith(b, StringComparison.Ordinal) || b.StartsWith(a, StringComparison.Ordinal))
                    )
                    {
                        return 2;
                    }
                }
                return 0;
            }

            string[] longer = left.Length > right.Length ? left : right;
            string[] shorter = left.Length > right.Length ? right : left;
            if (longer.Length != shorter.Length + 1 || (typeScope && shorter.Length < 2))
            {
                return 0;
            }
            if (shorter.Length == 1 && (shorter[0] == "of" || longer[0] == "register" || longer[1] == "error"))
            {
                return 0;
            }

            int skipped = 0;
            for (int i = 0; i < shorter.Length; i++)
            {
                if (shorter[i] != longer[i + skipped])
                {
                    if (skipped != 0 || shorter[i] != longer[i + 1])
                    {
                        return 0;
                    }
                    skipped++;
                }
            }
            return 1;
        }

        private static bool DimensionsConflict(string[] left, string[] right)
        {
            string? leftDimension = left.FirstOrDefault(IsDimensionWord);
            string? rightDimension = right.FirstOrDefault(IsDimensionWord);
            return leftDimension != null
                && rightDimension != null
                && !string.Equals(leftDimension, rightDimension, StringComparison.Ordinal);
        }

        private static bool IsDimensionWord(string word)
        {
            return word == "2d" || word == "3d";
        }

        private static string Singular(string word)
        {
            if (
                word.Length > 3
                && word.EndsWith("s", StringComparison.Ordinal)
                && !word.EndsWith("ss", StringComparison.Ordinal)
            )
            {
                return word.Substring(0, word.Length - 1);
            }

            return word;
        }
    }
}
