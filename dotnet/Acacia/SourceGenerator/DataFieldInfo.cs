// Roslyn incremental source generator that discovers concrete AcaciaDataAsset
// subclasses and emits managed/native data type registration.

using System.Collections.Immutable;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    /// <summary>A manifest field: its name and its <c>acacia_api_desc::FieldType</c> <c>{"kind":...}</c> tag.</summary>
    internal sealed class DataFieldInfo
    {
        public string Name { get; }

        public string TypeTagJson { get; }

        public DataFieldInfo(string name, string typeTagJson)
        {
            Name = name;
            TypeTagJson = typeTagJson;
        }
    }
}
