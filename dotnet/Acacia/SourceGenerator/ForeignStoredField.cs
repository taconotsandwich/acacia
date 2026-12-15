using System.Collections.Generic;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    /// <summary>A public field of a reference type from another assembly, as its storage declares it.</summary>
    internal sealed class ForeignStoredField
    {
        public string Name { get; }
        public string CodeTypeName { get; }
        public bool IsUnmanaged { get; }

        public ForeignStoredField(string name, string codeTypeName, bool isUnmanaged)
        {
            Name = name;
            CodeTypeName = codeTypeName;
            IsUnmanaged = isUnmanaged;
        }
    }
}
