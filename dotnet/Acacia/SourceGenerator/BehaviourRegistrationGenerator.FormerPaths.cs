using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        /// <summary>
        /// The dotted paths a native field reached through <paramref name="segments"/> (the script
        /// field first, a flattened aggregate leaf last) was stored under before: every combination
        /// of each segment's current name and its <c>[FormerlyNamed]</c> names, less the all-current
        /// one, the last segment varying fastest. A former name holding a dot is skipped, since it
        /// would read as a deeper path.
        /// </summary>
        private static IReadOnlyList<string> FormerPaths(IReadOnlyList<IFieldSymbol> segments)
        {
            List<string> paths = new List<string> { string.Empty };
            bool renamed = false;
            foreach (IFieldSymbol segment in segments)
            {
                string[] names = new[] { segment.Name }
                    .Concat(GeneratorTypes.FormerNames(segment).Where(name => name.IndexOf('.') < 0))
                    .Distinct(StringComparer.Ordinal)
                    .ToArray();
                renamed |= names.Length > 1;
                paths = paths
                    .SelectMany(prefix => names.Select(name => prefix.Length == 0 ? name : prefix + "." + name))
                    .ToList();
            }
            if (!renamed)
                return Array.Empty<string>();
            paths.RemoveAt(0);
            return paths;
        }

        /// <summary>
        /// Hands out the former paths of one native layout so that no two stored paths of it, current
        /// or former, are equal or one a dotted prefix of the other; a former path that would be is
        /// dropped. Fields claim in emission order, fixed before dynamic.
        /// </summary>
        private sealed class FormerPathClaims
        {
            private readonly List<string> claimed;

            public FormerPathClaims(IEnumerable<string> currentPaths)
            {
                claimed = currentPaths.ToList();
            }

            public IReadOnlyList<string> Claim(IReadOnlyList<string> formerPaths)
            {
                List<string> kept = new List<string>();
                foreach (string path in formerPaths)
                {
                    if (claimed.Any(other => PathsCollide(path, other)))
                        continue;
                    claimed.Add(path);
                    kept.Add(path);
                }
                return kept;
            }

            private static bool PathsCollide(string left, string right) =>
                string.Equals(left, right, StringComparison.Ordinal) ||
                left.StartsWith(right + ".", StringComparison.Ordinal) ||
                right.StartsWith(left + ".", StringComparison.Ordinal);
        }
    }
}
