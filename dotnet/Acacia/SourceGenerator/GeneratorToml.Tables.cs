using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text;

namespace Acacia.SourceGenerator
{
    internal static class GeneratorToml
    {
        internal static TomlTable Parse(string source) => new TableReader(source).Read();

        internal static TomlTable? TryParseTypedDocument(
            string? source,
            string expectedType,
            out string? error)
        {
            error = null;
            if (source == null)
            {
                return null;
            }
            try
            {
                TomlTable parsed = Parse(source);
                return string.Equals(parsed.OptionalString("type"), expectedType, StringComparison.Ordinal)
                    ? parsed
                    : null;
            }
            catch (FormatException failure)
            {
                if (source.IndexOf(expectedType, StringComparison.Ordinal) >= 0)
                {
                    error = failure.Message;
                }
                return null;
            }
        }

        private sealed class TableReader
        {
            private readonly string _source;
            private readonly HashSet<TomlTable> _declared = new HashSet<TomlTable>();
            private int _offset;

            internal TableReader(string source) => _source = source;
            private char Current => _offset < _source.Length ? _source[_offset] : '\0';

            internal TomlTable Read()
            {
                var root = new TomlTable();
                TomlTable section = root;
                SkipSpace(true);
                while (_offset < _source.Length)
                {
                    if (Take('['))
                    {
                        bool array = Take('[');
                        List<string> path = ReadKey();
                        Expect(']');
                        if (array) Expect(']');
                        TomlTable parent = Parent(root, path);
                        string key = path[path.Count - 1];
                        if (array)
                        {
                            if (!parent.TryGetValue(key, out object? existing))
                                parent.Add(key, existing = new List<object>());
                            if (!(existing is List<object> entries))
                                throw Error($"'{key}' is not an array of tables");
                            section = new TomlTable();
                            entries.Add(section);
                        }
                        else
                        {
                            section = Descend(parent, key);
                            if (!_declared.Add(section))
                                throw Error($"duplicate table '{string.Join(".", path)}'");
                        }
                    }
                    else
                    {
                        Assign(section);
                    }
                    SkipSpace(false);
                    if (Current != '\n' && Current != '\0')
                        throw Error("unexpected text after a value");
                    SkipSpace(true);
                }
                return root;
            }

            private void Assign(TomlTable section)
            {
                List<string> path = ReadKey();
                Expect('=');
                object value = ReadValue();
                TomlTable parent = Parent(section, path);
                string key = path[path.Count - 1];
                if (parent.ContainsKey(key))
                    throw Error($"duplicate key '{key}'");
                parent.Add(key, value);
                if (value is List<object>)
                    parent.MarkInlineArray(key);
            }

            private List<string> ReadKey()
            {
                var path = new List<string>();
                do
                {
                    SkipSpace(false);
                    if (Current == '"' || Current == '\'')
                    {
                        path.Add(ReadString());
                    }
                    else
                    {
                        int start = _offset;
                        while (IsBareKey(Current)) _offset++;
                        if (start == _offset) throw Error("expected a key");
                        path.Add(_source.Substring(start, _offset - start));
                    }
                    SkipSpace(false);
                } while (Take('.'));
                return path;
            }

            private static bool IsBareKey(char value) =>
                value >= 'a' && value <= 'z' || value >= 'A' && value <= 'Z'
                || value >= '0' && value <= '9' || value == '_' || value == '-';

            private TomlTable Parent(TomlTable root, List<string> path)
            {
                for (int i = 0; i < path.Count - 1; i++)
                    root = Descend(root, path[i]);
                return root;
            }

            private TomlTable Descend(TomlTable table, string key)
            {
                if (!table.TryGetValue(key, out object? value))
                {
                    var created = new TomlTable();
                    table.Add(key, created);
                    return created;
                }
                if (value is TomlTable child) return child;
                if (value is List<object> entries && entries.Count > 0
                    && entries[entries.Count - 1] is TomlTable last)
                    return last;
                throw Error($"'{key}' is not a table");
            }

            private object ReadValue()
            {
                SkipSpace(true);
                if (Current == '"' || Current == '\'') return ReadString();
                if (Take('['))
                {
                    var values = new List<object>();
                    SkipSpace(true);
                    while (!Take(']'))
                    {
                        values.Add(ReadValue());
                        SkipSpace(true);
                        if (Take(']')) return values;
                        Expect(',');
                        SkipSpace(true);
                    }
                    return values;
                }
                if (Take('{'))
                {
                    var table = new TomlTable();
                    SkipSpace(true);
                    while (!Take('}'))
                    {
                        Assign(table);
                        SkipSpace(true);
                        if (Take('}')) return table;
                        Expect(',');
                        SkipSpace(true);
                    }
                    return table;
                }
                int start = _offset;
                while (Current != '\0' && !char.IsWhiteSpace(Current)
                    && Current != ',' && Current != ']' && Current != '}' && Current != '#')
                    _offset++;
                string token = _source.Substring(start, _offset - start);
                if (token == "true") return true;
                if (token == "false") return false;
                string number = token.Replace("_", "");
                if (long.TryParse(number, NumberStyles.AllowLeadingSign, CultureInfo.InvariantCulture, out long integer))
                    return integer;
                if (double.TryParse(number, NumberStyles.Float, CultureInfo.InvariantCulture, out double scalar))
                    return scalar;
                throw Error($"invalid value '{token}'");
            }

            private string ReadString()
            {
                char quote = Current;
                _offset++;
                bool multiline = _offset + 1 < _source.Length
                    && _source[_offset] == quote && _source[_offset + 1] == quote;
                if (multiline)
                {
                    _offset += 2;
                    if (Current == '\r') _offset++;
                    if (Current == '\n') _offset++;
                }
                var text = new StringBuilder();
                while (_offset < _source.Length)
                {
                    char value = _source[_offset++];
                    if (value == quote)
                    {
                        if (!multiline) return text.ToString();
                        if (_offset + 1 < _source.Length && _source[_offset] == quote && _source[_offset + 1] == quote)
                        {
                            _offset += 2;
                            return text.ToString();
                        }
                    }
                    if (!multiline && (value == '\n' || value == '\r'))
                        throw Error("newline in a single-line string");
                    if (value != '\\' || quote == '\'')
                    {
                        text.Append(value);
                        continue;
                    }
                    if (_offset == _source.Length) throw Error("unterminated escape");
                    char escaped = _source[_offset++];
                    switch (escaped)
                    {
                        case 'b': text.Append('\b'); break;
                        case 't': text.Append('\t'); break;
                        case 'n': text.Append('\n'); break;
                        case 'f': text.Append('\f'); break;
                        case 'r': text.Append('\r'); break;
                        case '"': text.Append('"'); break;
                        case '\\': text.Append('\\'); break;
                        case 'u':
                        case 'U':
                            int length = escaped == 'u' ? 4 : 8;
                            if (_offset + length > _source.Length
                                || !int.TryParse(_source.Substring(_offset, length), NumberStyles.HexNumber,
                                    CultureInfo.InvariantCulture, out int code)
                                || code < 0 || code > 0x10ffff || code >= 0xd800 && code <= 0xdfff)
                                throw Error("invalid Unicode escape");
                            text.Append(char.ConvertFromUtf32(code));
                            _offset += length;
                            break;
                        default:
                            if (!multiline || !char.IsWhiteSpace(escaped))
                                throw Error($"invalid escape '\\{escaped}'");
                            while (char.IsWhiteSpace(Current)) _offset++;
                            break;
                    }
                }
                throw Error("unterminated string");
            }

            private void SkipSpace(bool newlines)
            {
                while (true)
                {
                    while (Current == ' ' || Current == '\t' || Current == '\r'
                        || newlines && Current == '\n')
                        _offset++;
                    if (Current != '#') return;
                    while (Current != '\0' && Current != '\n') _offset++;
                    if (!newlines) return;
                }
            }

            private bool Take(char value)
            {
                if (Current != value) return false;
                _offset++;
                return true;
            }

            private void Expect(char value)
            {
                SkipSpace(false);
                if (!Take(value)) throw Error($"expected '{value}'");
            }

            private FormatException Error(string message)
            {
                int line = 1;
                for (int i = 0; i < _offset; i++)
                    if (_source[i] == '\n') line++;
                return new FormatException($"line {line}: {message}");
            }
        }
    }

    internal sealed class TomlTable : Dictionary<string, object>
    {
        private readonly HashSet<string> _inlineArrays = new HashSet<string>(StringComparer.Ordinal);

        internal TomlTable() : base(StringComparer.Ordinal) { }

        internal void MarkInlineArray(string key) => _inlineArrays.Add(key);

        internal bool IsInlineArray(string key) => _inlineArrays.Contains(key);

        internal string? OptionalString(string key) =>
            TryGetValue(key, out object? value) ? value as string : null;

        internal long? OptionalInt64(string key) =>
            TryGetValue(key, out object? value) && value is long number ? number : null;

        internal string? String(string key)
        {
            if (!TryGetValue(key, out object? value)) return null;
            return value is string text ? text : throw new FormatException($"'{key}' must be a string");
        }

        internal TomlTable Table(string key)
        {
            if (!TryGetValue(key, out object? value)) return new TomlTable();
            return value is TomlTable table ? table : throw new FormatException($"'{key}' must be a table");
        }

        internal List<object> Array(string key)
        {
            if (!TryGetValue(key, out object? value)) return new List<object>();
            return value is List<object> array ? array : throw new FormatException($"'{key}' must be an array");
        }
    }
}
