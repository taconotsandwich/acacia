using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal sealed class AggregateRoleInfo
    {
        public string Name { get; }
        public INamedTypeSymbol Type { get; }

        public AggregateRoleInfo(string name, INamedTypeSymbol type)
        {
            Name = name;
            Type = type;
        }
    }
}
