using System;
using System.Collections.Generic;
using System.IO;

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
            }

            public string CrateName { get; }
            public string Kind { get; }
            public string TypeName { get; }
            public string Name { get; }
            public string Detail { get; }
            public string Normalized { get; }
        }

        internal sealed class RustTypeInfo
        {
            public RustTypeInfo(string crateName, string kind, string name)
            {
                CrateName = crateName;
                Kind = kind;
                Name = name;
            }

            public string CrateName { get; }
            public string Kind { get; set; }
            public string Name { get; }
            public List<RustMember> Members { get; } = new List<RustMember>();
            public List<RustMember> Variants { get; } = new List<RustMember>();
            public Dictionary<string, List<RustMember>> VariantFields { get; } =
                new Dictionary<string, List<RustMember>>(StringComparer.Ordinal);
        }

        public Dictionary<string, RustTypeInfo> TypesByName { get; } =
            new Dictionary<string, RustTypeInfo>(StringComparer.Ordinal);

        public List<RustMember> FreeItems { get; } = new List<RustMember>();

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
                    if (parts.Length < 6)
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

                    if (kind == "struct" || kind == "enum" || kind == "data_enum"
                        || kind == "trait" || kind == "type_alias" || kind == "union")
                    {
                        if (!catalog.TypesByName.TryGetValue(typeName, out RustTypeInfo? info))
                        {
                            info = new RustTypeInfo(crateName, kind, typeName);
                            catalog.TypesByName[typeName] = info;
                        }
                        else if (kind == "data_enum")
                        {
                            info.Kind = "data_enum";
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
                        catalog.FreeItems.Add(new RustMember(crateName, kind, string.Empty, memberName, detail));
                    }
                }
            }

            return catalog;
        }

        private static RustTypeInfo GetOrAddType(
            RustApiCatalog catalog,
            string crateName,
            string defaultKind,
            string typeName)
        {
            if (!catalog.TypesByName.TryGetValue(typeName, out RustTypeInfo? info))
            {
                info = new RustTypeInfo(crateName, defaultKind, typeName);
                catalog.TypesByName[typeName] = info;
            }

            return info;
        }
    }
}
