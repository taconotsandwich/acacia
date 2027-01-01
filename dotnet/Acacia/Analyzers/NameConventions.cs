using System;
using System.IO;
using System.Linq;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Acacia.Analyzers
{
    internal static class NameConventions
    {
        public static bool IsExemptSourceFile(SyntaxTree tree)
        {
            string path = NormalizePath(tree.FilePath);
            if (string.IsNullOrEmpty(path))
            {
                return true;
            }

            if (
                path.IndexOf("/obj/", StringComparison.OrdinalIgnoreCase) >= 0
                || path.IndexOf("/bin/", StringComparison.OrdinalIgnoreCase) >= 0
                || path.IndexOf("/dotnet/Acacia/Analyzers/Markers/", StringComparison.OrdinalIgnoreCase) >= 0
            )
            {
                return true;
            }

            string fileName = Path.GetFileName(path);
            if (
                fileName.EndsWith(".g.cs", StringComparison.OrdinalIgnoreCase)
                || fileName.EndsWith(".generated.cs", StringComparison.OrdinalIgnoreCase)
                || string.Equals(fileName, "AssemblyInfo.cs", StringComparison.OrdinalIgnoreCase)
                || string.Equals(fileName, "GlobalUsings.cs", StringComparison.OrdinalIgnoreCase)
            )
            {
                return true;
            }

            if (string.Equals(fileName, "Program.cs", StringComparison.OrdinalIgnoreCase))
            {
                SyntaxNode root = tree.GetRoot();
                if (root is CompilationUnitSyntax unit && unit.Members.OfType<GlobalStatementSyntax>().Any())
                {
                    return true;
                }
            }

            return false;
        }

        public static bool IsExcludedInteropTypeName(string name)
        {
            return name.StartsWith("Ffi", StringComparison.Ordinal)
                || name.EndsWith("Ffi", StringComparison.Ordinal)
                || string.Equals(name, "NativeMethods", StringComparison.Ordinal);
        }

        public static string NormalizePath(string path)
        {
            if (string.IsNullOrEmpty(path))
            {
                return string.Empty;
            }

            string slashed = path.Replace('\\', '/');
            if (
                slashed.IndexOf("/./", StringComparison.Ordinal) < 0
                && slashed.IndexOf("/../", StringComparison.Ordinal) < 0
            )
            {
                return slashed;
            }

            bool leadingSlash = slashed[0] == '/';
            string[] parts = slashed.Split('/');
            var stack = new System.Collections.Generic.List<string>(parts.Length);
            for (int i = 0; i < parts.Length; i++)
            {
                string part = parts[i];
                if (part.Length == 0 || part == ".")
                {
                    continue;
                }

                if (part == ".." && stack.Count > 0 && stack[stack.Count - 1] != "..")
                {
                    stack.RemoveAt(stack.Count - 1);
                    continue;
                }

                stack.Add(part);
            }

            string joined = string.Join("/", stack);
            return leadingSlash ? "/" + joined : joined;
        }

        public static string? ExpectedNamespaceFromPath(string filePath)
        {
            string normalized = NormalizePath(filePath);
            if (string.IsNullOrEmpty(normalized))
            {
                return null;
            }

            const string marker = "/dotnet/";
            int idx = normalized.IndexOf(marker, StringComparison.OrdinalIgnoreCase);
            string relative;
            if (idx >= 0)
            {
                relative = normalized.Substring(idx + marker.Length);
            }
            else if (normalized.StartsWith("dotnet/", StringComparison.OrdinalIgnoreCase))
            {
                relative = normalized.Substring("dotnet/".Length);
            }
            else
            {
                return null;
            }

            int lastSlash = relative.LastIndexOf('/');
            if (lastSlash <= 0)
            {
                return null;
            }

            string folder = relative.Substring(0, lastSlash);
            return folder.Replace('/', '.');
        }

        public static string? CheckSpelling(string name)
        {
            if (string.IsNullOrEmpty(name))
            {
                return null;
            }

            if (ContainsSeparatedDimension(name))
            {
                return "attach '2D'/'3D' directly to the word without an underscore separator";
            }

            if (ContainsLowercaseDimension(name))
            {
                return "spell dimension suffixes uppercase as '2D'/'3D'";
            }

            int i = 0;
            while (i < name.Length)
            {
                if (!char.IsUpper(name[i]) || (i > 0 && name[i] == 'D' && (name[i - 1] == '2' || name[i - 1] == '3')))
                {
                    i++;
                    continue;
                }

                int start = i;
                while (i < name.Length && char.IsUpper(name[i]))
                {
                    i++;
                }
                int end = i;
                while (i < name.Length && char.IsLower(name[i]))
                {
                    i++;
                }

                // GPUReadback splits before R, but the s in VCAs is a plural suffix.
                if (i > end && !(i == end + 1 && name[end] == 's'))
                {
                    end--;
                    string word = name.Substring(end, i - end);
                    if (
                        word
                        is "Ui"
                            or "Ik"
                            or "Gc"
                            or "Io"
                            or "Ai"
                            or "Ar"
                            or "Vr"
                            or "Xr"
                            or "Uv"
                            or "Ip"
                            or "Os"
                            or "Fk"
                    )
                    {
                        return $"use '{word.ToUpperInvariant()}' instead of '{word}'";
                    }
                }

                if (end - start >= 3)
                {
                    string acronym = name.Substring(start, end - start);
                    // IOS is a product name that keeps its OS, as MacOS does.
                    if (acronym == "IOS")
                    {
                        continue;
                    }

                    return $"use '{acronym[0] + acronym.Substring(1).ToLowerInvariant()}' instead of '{acronym}'";
                }
            }

            return null;
        }

        public static bool ContainsSeparatedDimension(string name)
        {
            for (int i = 0; i + 2 < name.Length; i++)
            {
                if (
                    name[i] == '_'
                    && (name[i + 1] == '2' || name[i + 1] == '3')
                    && (name[i + 2] == 'D' || name[i + 2] == 'd')
                )
                {
                    bool endBoundary = i + 3 == name.Length || !char.IsLower(name[i + 3]);
                    if (endBoundary)
                    {
                        return true;
                    }
                }
            }

            return false;
        }

        public static bool ContainsLowercaseDimension(string name)
        {
            for (int i = 1; i + 1 < name.Length; i++)
            {
                if ((name[i] == '2' || name[i] == '3') && name[i + 1] == 'd')
                {
                    bool prevIsLetter = char.IsLetter(name[i - 1]);
                    bool endBoundary = i + 2 == name.Length || !char.IsLower(name[i + 2]);
                    if (prevIsLetter && endBoundary)
                    {
                        return true;
                    }
                }
            }

            return false;
        }

        public static string NormalizeIdentifierWords(string name)
        {
            var chars = new char[name.Length];
            int count = 0;
            for (int i = 0; i < name.Length; i++)
            {
                char ch = name[i];
                if (ch == '_')
                {
                    continue;
                }

                chars[count++] = char.ToLowerInvariant(ch);
            }

            return new string(chars, 0, count);
        }

        public static string ToSnakeCase(string pascalName)
        {
            if (string.IsNullOrEmpty(pascalName))
            {
                return string.Empty;
            }

            var sb = new System.Text.StringBuilder(pascalName.Length + 8);
            for (int i = 0; i < pascalName.Length; i++)
            {
                char ch = pascalName[i];
                if (ch == '_')
                {
                    if (sb.Length > 0 && sb[sb.Length - 1] != '_')
                    {
                        sb.Append('_');
                    }

                    continue;
                }

                bool isUpper = char.IsUpper(ch);
                bool isDigit = char.IsDigit(ch);
                if (i > 0 && sb.Length > 0 && sb[sb.Length - 1] != '_')
                {
                    char prev = pascalName[i - 1];
                    bool prevLower = char.IsLower(prev);
                    bool prevUpper = char.IsUpper(prev);
                    bool prevDigit = char.IsDigit(prev);
                    bool nextLower = i + 1 < pascalName.Length && char.IsLower(pascalName[i + 1]);

                    bool isDimensionD = (ch == 'D' || ch == 'd') && (prev == '2' || prev == '3');
                    if (isUpper && !isDimensionD && (prevLower || prevDigit || (prevUpper && nextLower)))
                    {
                        sb.Append('_');
                    }
                    else if (
                        isDigit
                        && !prevDigit
                        && (ch == '2' || ch == '3')
                        && i + 1 < pascalName.Length
                        && (pascalName[i + 1] == 'D' || pascalName[i + 1] == 'd')
                    )
                    {
                        sb.Append('_');
                    }
                }

                sb.Append(char.ToLowerInvariant(ch));
            }

            return sb.ToString();
        }
    }
}
