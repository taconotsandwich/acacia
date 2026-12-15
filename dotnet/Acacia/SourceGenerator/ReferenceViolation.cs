using System.Collections.Generic;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal sealed class ReferenceViolation
    {
        public ReferenceViolationKind Kind { get; }
        public string FieldName { get; }
        public string Detail { get; }
        public string? ImplementationName { get; }
        public Location Location { get; }

        public ReferenceViolation(
            ReferenceViolationKind kind,
            string fieldName,
            string detail,
            Location location,
            string? implementationName = null
        )
        {
            Kind = kind;
            FieldName = fieldName;
            Detail = detail;
            Location = location;
            ImplementationName = implementationName;
        }
    }
}
