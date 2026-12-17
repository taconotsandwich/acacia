using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Acacia.Analyzers
{
    internal sealed class RustApiCatalog
    {
        internal sealed class RustMember
        {
            public RustMember(string crateName, string kind, string typeName, string name, string detail)
            {
                CrateName = crateName;
                Kind = kind;
                TypeName = typeName;
                Name = name;
                Detail = detail;
                Normalized = NameConventions.NormalizeIdentifierWords(name);
                PairKey = kind is "method" or "fn" ? ParsePairKey(name) : null;
                ModuleHomes = new HashSet<string>(StringComparer.Ordinal);
                if (kind is "const" or "field")
                {
                    IsAssociated = kind == "const";
                }

                if (!string.IsNullOrEmpty(detail))
                {
                    string[] tokens = detail.Split('|');
                    for (int i = 0; i < tokens.Length; i++)
                    {
                        string tok = tokens[i];
                        if (string.Equals(tok, "fallible", StringComparison.Ordinal))
                        {
                            IsFallible = true;
                        }
                        else if (tok is "assoc" or "self")
                        {
                            IsAssociated = tok == "assoc";
                        }
                        else if (string.Equals(tok, "trait", StringComparison.Ordinal))
                        {
                            IsTraitMethod = true;
                        }
                        else if (tok.StartsWith("mods=", StringComparison.Ordinal))
                        {
                            string mods = tok.Substring("mods=".Length);
                            foreach (string mod in mods.Split(','))
                            {
                                if (mod.Length > 0)
                                {
                                    ModuleHomes.Add(NameConventions.NormalizeIdentifierWords(mod));
                                }
                            }
                        }
                    }
                }
            }

            public string CrateName { get; }
            public string Kind { get; }
            public string TypeName { get; }
            public string Name { get; }
            public string Detail { get; }
            public string Normalized { get; }

            /// <summary>
            /// The normalized name of the member this one pairs with when it has no C# twin of its
            /// own: <c>x_mut</c> pairs with <c>x</c>, and the builder <c>with_x</c> pairs with the
            /// field <c>x</c>. Null when the member pairs with nothing.
            /// </summary>
            public string? PairKey { get; }

            public bool IsFallible { get; }
            public bool IsTraitMethod { get; }

            /// <summary>
            /// Whether the member belongs to its type rather than to a value: true for a constant or
            /// an associated function, false for a field or a <c>self</c> method, and null for a trait
            /// method, whose list entry does not say.
            /// </summary>
            public bool? IsAssociated { get; }

            public HashSet<string> ModuleHomes { get; }

            /// <summary>
            /// Whether a C# member that is static or not can be this member's twin: an associated
            /// item pairs only with a static member, and a field or <c>self</c> method only with an
            /// instance one. A member of a C# static class pairs with either: the class has no
            /// values and stands for a Rust resource, whose methods take <c>self</c>.
            /// </summary>
            public bool AgreesWith(bool csStatic, bool inStaticClass) =>
                inStaticClass || IsAssociated == null || IsAssociated == csStatic;

            public bool Matches(HashSet<string> csKeys, bool fieldOrProperty = false)
            {
                return csKeys.Contains(Normalized)
                    || (
                        PairKey != null
                        && (fieldOrProperty || !Name.StartsWith("with_", StringComparison.Ordinal))
                        && csKeys.Contains(PairKey)
                    );
            }

            private static string? ParsePairKey(string name)
            {
                const string mutSuffix = "_mut";
                const string withPrefix = "with_";
                if (name.Length > mutSuffix.Length && name.EndsWith(mutSuffix, StringComparison.Ordinal))
                {
                    return NameConventions.NormalizeIdentifierWords(name.Substring(0, name.Length - mutSuffix.Length));
                }

                if (name.Length > withPrefix.Length && name.StartsWith(withPrefix, StringComparison.Ordinal))
                {
                    return NameConventions.NormalizeIdentifierWords(name.Substring(withPrefix.Length));
                }

                return null;
            }
        }

        internal sealed class RustTypeInfo
        {
            public RustTypeInfo(string crateName, string kind, string name, string detail, bool isPlaceholder = false)
            {
                CrateName = crateName;
                Kind = kind;
                Name = name;
                IsPlaceholder = isPlaceholder;
                AliasTargetKind = ParseAliasTargetKind(detail);
                OrderedPublicFields = ParseOrderedPublicFields(detail);
            }

            public string CrateName { get; set; }
            public string Kind { get; set; }
            public string Name { get; }
            public bool IsPlaceholder { get; set; }
            public string? AliasTargetKind { get; set; }
            public string EffectiveKind => AliasTargetKind ?? Kind;
            public List<string> OrderedPublicFields { get; set; }
            public List<RustMember> Members { get; } = new List<RustMember>();
            public List<RustMember> Variants { get; } = new List<RustMember>();
            public Dictionary<string, List<RustMember>> VariantFields { get; } =
                new Dictionary<string, List<RustMember>>(StringComparer.Ordinal);

            public bool HasNewMethod =>
                Members.Any(m => m.Kind == "method" && string.Equals(m.Name, "new", StringComparison.Ordinal));

            internal static string? ParseAliasTargetKind(string detail)
            {
                if (string.IsNullOrEmpty(detail))
                {
                    return null;
                }

                foreach (string tok in detail.Split('|'))
                {
                    if (tok.StartsWith("alias_kind=", StringComparison.Ordinal))
                    {
                        string val = tok.Substring("alias_kind=".Length);
                        if (val.Length > 0)
                        {
                            return val;
                        }
                    }
                }

                return null;
            }

            internal static List<string> ParseOrderedPublicFields(string detail)
            {
                var result = new List<string>();
                if (string.IsNullOrEmpty(detail))
                {
                    return result;
                }

                foreach (string tok in detail.Split('|'))
                {
                    if (tok.StartsWith("pub_fields=", StringComparison.Ordinal))
                    {
                        string raw = tok.Substring("pub_fields=".Length);
                        foreach (string f in raw.Split(','))
                        {
                            if (f.Length > 0)
                            {
                                result.Add(f);
                            }
                        }
                    }
                }

                return result;
            }
        }

        public Dictionary<string, RustTypeInfo> TypesByName { get; } =
            new Dictionary<string, RustTypeInfo>(StringComparer.Ordinal);

        public List<RustMember> FreeItems { get; } = new List<RustMember>();

        public Dictionary<string, List<RustMember>> FreeItemsByModuleHome { get; } =
            new Dictionary<string, List<RustMember>>(StringComparer.Ordinal);

        public Dictionary<string, RustMember> AttributesByNormalized { get; } =
            new Dictionary<string, RustMember>(StringComparer.Ordinal);

        /// <summary>
        /// The path that names a Rust script item in a NoCSharpTwin entry: the crate name with
        /// underscores, then <c>::</c>, then the item as the twin check displays it.
        /// </summary>
        public static string ItemPath(string crateName, string display) => crateName.Replace('-', '_') + "::" + display;

        /// <summary>Every script item the twin check reports on, by its NoCSharpTwin path.</summary>
        public HashSet<string> ItemPaths()
        {
            var paths = new HashSet<string>(StringComparer.Ordinal);
            foreach (RustTypeInfo type in TypesByName.Values)
            {
                if (NameConventions.IsExcludedInteropTypeName(type.Name))
                {
                    continue;
                }

                paths.Add(ItemPath(type.CrateName, type.Name));
                foreach (RustMember variant in type.Variants)
                {
                    paths.Add(ItemPath(variant.CrateName, type.Name + "::" + variant.Name));
                }

                foreach (RustMember member in type.Members)
                {
                    paths.Add(ItemPath(member.CrateName, type.Name + "::" + member.Name));
                }
            }

            foreach (RustMember freeItem in FreeItems)
            {
                paths.Add(ItemPath(freeItem.CrateName, freeItem.Name));
            }

            foreach (RustMember attribute in AttributesByNormalized.Values)
            {
                paths.Add(ItemPath(attribute.CrateName, attribute.Name));
            }

            return paths;
        }

        public static RustApiCatalog ParseForAssembly(string text, string targetAssembly)
        {
            var catalog = new RustApiCatalog();
            using (var reader = new StringReader(text))
            {
                string? line;
                while ((line = reader.ReadLine()) != null)
                {
                    if (line.Length == 0 || line[0] == '#')
                    {
                        continue;
                    }

                    string[] parts = line.Split('\t');
                    if (parts.Length < 7)
                    {
                        continue;
                    }

                    if (!string.Equals(parts[6], "script", StringComparison.Ordinal))
                    {
                        continue;
                    }

                    string crateName = parts[0];
                    string target = parts[1];
                    if (!string.Equals(target, targetAssembly, StringComparison.Ordinal))
                    {
                        continue;
                    }

                    string kind = parts[2];
                    string typeName = parts[3];
                    string memberName = parts[4];
                    string detail = parts[5];

                    if (
                        kind == "struct"
                        || kind == "enum"
                        || kind == "data_enum"
                        || kind == "trait"
                        || kind == "type_alias"
                        || kind == "union"
                    )
                    {
                        if (!catalog.TypesByName.TryGetValue(typeName, out RustTypeInfo? info))
                        {
                            info = new RustTypeInfo(crateName, kind, typeName, detail);
                            catalog.TypesByName[typeName] = info;
                        }
                        else
                        {
                            if (info.IsPlaceholder)
                            {
                                info.CrateName = crateName;
                                info.Kind = kind;
                                info.IsPlaceholder = false;
                            }
                            else if (kind == "data_enum")
                            {
                                info.Kind = "data_enum";
                            }

                            if (info.AliasTargetKind == null && !string.IsNullOrEmpty(detail))
                            {
                                info.AliasTargetKind = RustTypeInfo.ParseAliasTargetKind(detail);
                            }

                            if (info.OrderedPublicFields.Count == 0 && !string.IsNullOrEmpty(detail))
                            {
                                info.OrderedPublicFields = RustTypeInfo.ParseOrderedPublicFields(detail);
                            }
                        }
                    }
                    else if (kind == "attribute" && !string.IsNullOrEmpty(memberName))
                    {
                        var attrMember = new RustMember(crateName, kind, string.Empty, memberName, detail);
                        if (!catalog.AttributesByNormalized.ContainsKey(attrMember.Normalized))
                        {
                            catalog.AttributesByNormalized[attrMember.Normalized] = attrMember;
                        }
                    }
                    else if (kind == "variant")
                    {
                        RustTypeInfo info = GetOrAddType(catalog, crateName, "enum", typeName);
                        info.Variants.Add(new RustMember(crateName, kind, typeName, memberName, detail));
                    }
                    else if (kind == "variant_field")
                    {
                        int sep = typeName.IndexOf("::", StringComparison.Ordinal);
                        if (sep > 0)
                        {
                            string enumName = typeName.Substring(0, sep);
                            string variantName = typeName.Substring(sep + 2);
                            RustTypeInfo info = GetOrAddType(catalog, crateName, "data_enum", enumName);
                            info.Kind = "data_enum";
                            if (!info.VariantFields.TryGetValue(variantName, out List<RustMember>? fields))
                            {
                                fields = new List<RustMember>();
                                info.VariantFields[variantName] = fields;
                            }

                            fields.Add(new RustMember(crateName, kind, typeName, memberName, detail));
                        }
                    }
                    else if (!string.IsNullOrEmpty(typeName))
                    {
                        RustTypeInfo info = GetOrAddType(catalog, crateName, "struct", typeName);
                        info.Members.Add(new RustMember(crateName, kind, typeName, memberName, detail));
                    }
                    else if (!string.IsNullOrEmpty(memberName))
                    {
                        var freeMember = new RustMember(crateName, kind, string.Empty, memberName, detail);
                        catalog.FreeItems.Add(freeMember);
                        if (kind == "fn" || kind == "const")
                        {
                            foreach (string home in freeMember.ModuleHomes)
                            {
                                if (!catalog.FreeItemsByModuleHome.TryGetValue(home, out List<RustMember>? list))
                                {
                                    list = new List<RustMember>();
                                    catalog.FreeItemsByModuleHome[home] = list;
                                }

                                list.Add(freeMember);
                            }
                        }
                    }
                }
            }

            return catalog;
        }

        private static RustTypeInfo GetOrAddType(
            RustApiCatalog catalog,
            string crateName,
            string defaultKind,
            string typeName
        )
        {
            if (!catalog.TypesByName.TryGetValue(typeName, out RustTypeInfo? info))
            {
                info = new RustTypeInfo(crateName, defaultKind, typeName, string.Empty, isPlaceholder: true);
                catalog.TypesByName[typeName] = info;
            }

            return info;
        }
    }
}
