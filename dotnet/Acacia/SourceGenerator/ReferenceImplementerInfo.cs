using System.Collections.Generic;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal sealed class ReferenceImplementerInfo
    {
        public string FullyQualifiedName { get; }
        public ulong TypeId { get; }

        public ReferenceImplementerInfo(string fullyQualifiedName, ulong typeId)
        {
            FullyQualifiedName = fullyQualifiedName;
            TypeId = typeId;
        }
    }
}
