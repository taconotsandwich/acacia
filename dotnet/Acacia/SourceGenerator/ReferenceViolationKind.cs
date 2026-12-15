using System.Collections.Generic;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal enum ReferenceViolationKind
    {
        StructImplementation,
        UnsupportedContract,
        InvalidInitializer,
    }
}
