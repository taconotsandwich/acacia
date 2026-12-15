using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    internal sealed class InputSource
    {
        internal InputSource(string path, string text, TomlTable? root, string? error)
        {
            Path = path;
            Text = text;
            Root = root;
            Error = error;
        }

        internal string Path { get; }
        internal string Text { get; }
        internal TomlTable? Root { get; }
        internal string? Error { get; }
    }
}
