using System;
using System.Collections.Generic;
using System.Text;

namespace Acacia.SourceGenerator
{
    internal sealed class TomlTable : Dictionary<string, object>
    {
        private readonly HashSet<string> _inlineArrays = new HashSet<string>(StringComparer.Ordinal);

        internal TomlTable()
            : base(StringComparer.Ordinal) { }

        internal void MarkInlineArray(string key) => _inlineArrays.Add(key);

        internal bool IsInlineArray(string key) => _inlineArrays.Contains(key);

        internal string? OptionalString(string key) => TryGetValue(key, out object? value) ? value as string : null;

        internal long? OptionalInt64(string key) =>
            TryGetValue(key, out object? value) && value is long number ? number : null;

        internal string? String(string key)
        {
            if (!TryGetValue(key, out object? value))
                return null;
            return value is string text ? text : throw new FormatException($"'{key}' must be a string");
        }

        internal TomlTable Table(string key)
        {
            if (!TryGetValue(key, out object? value))
                return new TomlTable();
            return value is TomlTable table ? table : throw new FormatException($"'{key}' must be a table");
        }

        internal List<object> Array(string key)
        {
            if (!TryGetValue(key, out object? value))
                return new List<object>();
            return value is List<object> array ? array : throw new FormatException($"'{key}' must be an array");
        }
    }
}
