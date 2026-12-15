#if !NET6_0_OR_GREATER
using System;
using System.Linq;
#endif

namespace Acacia.Shared
{
    /// <summary>
    /// Shared editor declaration, asset path, tool id, menu path, URL, and agentic tool name
    /// validation rules used by both SourceGenerator and Editor.
    /// </summary>
    internal static class EditorDeclarationValidation
    {
        internal static readonly string[] BuiltinToolIds = { "select", "move", "rotate", "scale" };

        internal static bool IsBuiltinToolId(string? id) => id != null && Array.IndexOf(BuiltinToolIds, id) >= 0;

        /// <summary>
        /// Why <paramref name="path"/> is not a project asset path (<c>assets/</c> then one or
        /// more segments, forward slashes, no <c>.</c> or <c>..</c>), or null when valid.
        /// </summary>
        internal static string? ProjectAssetPathError(string? path)
        {
            if (path == null)
                return "it must be a string";
            if (path.Any(c => (char.IsWhiteSpace(c) && c != ' ') || char.IsControl(c)) || path.Trim() != path)
            {
                return "it has padding or control characters";
            }
            if (path.IndexOf('\\') >= 0)
                return "it must use forward slashes";
            if (!path.StartsWith("assets/", StringComparison.Ordinal))
                return "it must start with assets/";
            if (
                path.Substring("assets/".Length)
                    .Split('/')
                    .Any(segment => segment.Length == 0 || segment == "." || segment == "..")
            )
            {
                return "it must name a file without empty, . or .. segments";
            }
            return null;
        }

        /// <summary>
        /// Why <paramref name="path"/> is not an Add Component menu path (one or more
        /// <c>/</c>-separated nonempty unpadded segments), or null when valid.
        /// </summary>
        internal static string? MenuPathError(string? path)
        {
            if (path == null)
                return "it must be a string";
            string[] segments = path.Split('/');
            if (segments.Any(segment => segment.Trim().Length == 0))
                return "every '/'-separated segment must be nonempty";
            if (segments.Any(segment => segment.Trim() != segment))
                return "segments must not start or end with whitespace";
            return null;
        }

        /// <summary>
        /// Whether <paramref name="url"/> is <c>http://</c> or <c>https://</c> followed by a host,
        /// with no whitespace or control character.
        /// </summary>
        internal static bool IsAbsoluteHttpUrl(string? url)
        {
            if (url == null)
                return false;
            string? rest =
                url.StartsWith("https://", StringComparison.Ordinal) ? url.Substring("https://".Length)
                : url.StartsWith("http://", StringComparison.Ordinal) ? url.Substring("http://".Length)
                : null;
            if (rest == null)
                return false;
            int hostEnd = rest.IndexOfAny(new[] { '/', '?', '#' });
            return (hostEnd < 0 ? rest.Length : hostEnd) > 0
                && !url.Any(c => char.IsWhiteSpace(c) || char.IsControl(c));
        }

        internal static bool IsValidAgenticToolName(string? name) =>
            !string.IsNullOrEmpty(name)
            && name!.Length <= 160
            && name.All(c =>
                (c >= 'a' && c <= 'z')
                || (c >= 'A' && c <= 'Z')
                || (c >= '0' && c <= '9')
                || c == '.'
                || c == '_'
                || c == '-'
            );

        internal static bool HasEmptyPathSegment(string path) => path.Split('/').Any(string.IsNullOrWhiteSpace);

        internal static string? EditorMenuPathError(string? path)
        {
            if (path == null || string.IsNullOrWhiteSpace(path))
                return "the menu path must not be empty.";
            if (path.Trim() != path)
                return $"menu path '{path}' must not have leading or trailing whitespace.";
            string[] segments = path.Split('/');
            if (segments.Any(string.IsNullOrWhiteSpace))
                return $"menu path '{path}' must not contain empty segments.";
            if (segments.Length < 2)
                return $"menu path '{path}' must name a menu and an item, as in 'Tools/Bake'.";
            return null;
        }

        internal static string? EditorSettingsPathError(string? path)
        {
            if (path == null || string.IsNullOrWhiteSpace(path))
                return "the settings path must not be empty.";
            if (path.Trim() != path)
                return $"settings path '{path}' must not have leading or trailing whitespace.";
            if (HasEmptyPathSegment(path))
                return $"settings path '{path}' must not contain empty segments.";
            return null;
        }

        internal static string? EditorIdError(string? id, string label)
        {
            if (id == null || string.IsNullOrWhiteSpace(id))
                return $"the {label} must not be empty.";
            if (id.Trim() != id)
                return $"{label} '{id}' must not have leading or trailing whitespace.";
            return null;
        }

        internal static string? EditorToolIdError(string? id)
        {
            if (EditorIdError(id, "tool id") is string error)
                return error;
            if (IsBuiltinToolId(id))
                return $"tool id '{id}' is a built-in tool id.";
            return null;
        }
    }
}
