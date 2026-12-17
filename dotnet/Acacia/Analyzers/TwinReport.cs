using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Diagnostics;

namespace Acacia.Analyzers
{
    /// <summary>
    /// Collects the twin check's one-sided items per scope, then reports them: an item on one
    /// side only is a missing twin, and a C# item and a Rust item of the same scope that name
    /// the same concept differently are one name mismatch.
    /// </summary>
    internal sealed class TwinReport
    {
        public const string TypeScope = "type";
        public const string AttributeScope = "attribute";
        public const string FreeScope = "free";

        private sealed class CsItem
        {
            public CsItem(Location location, string label, string display, string pairName, bool? isStatic)
            {
                Location = location;
                Label = label;
                Display = display;
                PairName = pairName;
                IsStatic = isStatic;
            }

            public Location Location { get; }
            public string Label { get; }
            public string Display { get; }
            public string PairName { get; }
            public bool? IsStatic { get; }
        }

        private sealed class RustItem
        {
            public RustItem(string label, string display, string crateName, string pairName, bool? isStatic)
            {
                Label = label;
                Display = display;
                CrateName = crateName;
                PairName = pairName;
                IsStatic = isStatic;
            }

            public string Label { get; }
            public string Display { get; }
            public string CrateName { get; }
            public string PairName { get; }
            public bool? IsStatic { get; }
        }

        private readonly HashSet<string> declaredNoCSharpTwin;

        private readonly HashSet<string> suppressed = new HashSet<string>(StringComparer.Ordinal);

        private readonly HashSet<string> twinned = new HashSet<string>(StringComparer.Ordinal);

        private readonly Dictionary<string, List<CsItem>> csByScope = new Dictionary<string, List<CsItem>>(
            StringComparer.Ordinal
        );

        private readonly Dictionary<string, List<RustItem>> rustByScope = new Dictionary<string, List<RustItem>>(
            StringComparer.Ordinal
        );

        /// <param name="declaredNoCSharpTwin">
        /// The Rust item paths the assembly declares as having no C# twin; a declared item that
        /// has none is left out of the report and out of the name pairing.
        /// </param>
        public TwinReport(HashSet<string> declaredNoCSharpTwin)
        {
            this.declaredNoCSharpTwin = declaredNoCSharpTwin;
        }

        /// <summary>The declared paths whose item was found without a C# twin.</summary>
        public HashSet<string> SuppressedPaths => suppressed;

        /// <summary>The declared paths whose item has a C# twin.</summary>
        public HashSet<string> TwinnedPaths => twinned;

        public static string MembersScope(string rustTypeName) => "members:" + rustTypeName;

        public static string VariantsScope(string rustTypeName) => "variants:" + rustTypeName;

        public static string StaticScope(string normalizedClassName) => "static:" + normalizedClassName;

        /// <param name="isStatic">
        /// Whether a member belongs to its type rather than to a value, for the name pairing; null
        /// for an item that is no member or may pair with either, such as a member of a C# static
        /// class.
        /// </param>
        public void CsMissing(
            string scope,
            Location location,
            string label,
            string display,
            string pairName,
            bool? isStatic = null
        )
        {
            if (!csByScope.TryGetValue(scope, out List<CsItem>? list))
            {
                list = new List<CsItem>();
                csByScope[scope] = list;
            }

            list.Add(new CsItem(location, label, display, pairName, isStatic));
        }

        public void RustTwinned(string crateName, string display)
        {
            string path = RustApiCatalog.ItemPath(crateName, display);
            if (declaredNoCSharpTwin.Contains(path))
            {
                twinned.Add(path);
            }
        }

        /// <param name="isStatic">
        /// Whether a member belongs to its type (a constant or associated function) rather than to
        /// a value (a field or <c>self</c> method), for the name pairing; null for an item that is
        /// no member or may pair with either, such as a trait method.
        /// </param>
        public void RustMissing(
            string scope,
            string label,
            string display,
            string crateName,
            string pairName,
            bool? isStatic = null
        )
        {
            string path = RustApiCatalog.ItemPath(crateName, display);
            if (declaredNoCSharpTwin.Contains(path))
            {
                suppressed.Add(path);
                return;
            }

            if (!rustByScope.TryGetValue(scope, out List<RustItem>? list))
            {
                list = new List<RustItem>();
                rustByScope[scope] = list;
            }

            list.Add(new RustItem(label, display, crateName, pairName, isStatic));
        }

        public void Flush(CompilationAnalysisContext context, string assemblyName)
        {
            var scopes = new SortedSet<string>(csByScope.Keys, StringComparer.Ordinal);
            scopes.UnionWith(rustByScope.Keys);
            foreach (string scope in scopes)
            {
                List<CsItem> csItems = csByScope.TryGetValue(scope, out List<CsItem>? cs) ? cs : new List<CsItem>();
                List<RustItem> rustItems = rustByScope.TryGetValue(scope, out List<RustItem>? rust)
                    ? rust
                    : new List<RustItem>();

                List<(int Cs, int Rust)> pairs = NameMismatchPairer.Pair(
                    csItems.Select(item => (item.PairName, item.Label, item.IsStatic)).ToList(),
                    rustItems.Select(item => (item.PairName, item.Label, item.IsStatic)).ToList(),
                    typeScope: scope == TypeScope || scope == AttributeScope
                );

                var pairedCs = new HashSet<int>();
                var pairedRust = new HashSet<int>();
                foreach ((int csIndex, int rustIndex) in pairs)
                {
                    pairedCs.Add(csIndex);
                    pairedRust.Add(rustIndex);
                    CsItem csItem = csItems[csIndex];
                    RustItem rustItem = rustItems[rustIndex];
                    context.ReportDiagnostic(
                        Diagnostic.Create(
                            DiagnosticDescriptors.NameMismatch,
                            csItem.Location,
                            csItem.Label,
                            csItem.Display,
                            rustItem.Label,
                            rustItem.Display,
                            rustItem.CrateName
                        )
                    );
                }

                for (int i = 0; i < csItems.Count; i++)
                {
                    if (pairedCs.Contains(i))
                    {
                        continue;
                    }

                    context.ReportDiagnostic(
                        Diagnostic.Create(
                            DiagnosticDescriptors.MissingRustTwin,
                            csItems[i].Location,
                            csItems[i].Label,
                            csItems[i].Display
                        )
                    );
                }

                for (int i = 0; i < rustItems.Count; i++)
                {
                    if (pairedRust.Contains(i))
                    {
                        continue;
                    }

                    context.ReportDiagnostic(
                        Diagnostic.Create(
                            DiagnosticDescriptors.MissingCSharpTwin,
                            Location.None,
                            rustItems[i].Label,
                            rustItems[i].Display,
                            rustItems[i].CrateName,
                            assemblyName
                        )
                    );
                }
            }
        }
    }
}
