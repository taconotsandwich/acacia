using System.Collections.Generic;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal sealed class ClassAttributeViolation
    {
        public string Reason { get; }
        public Location? Location { get; }

        public ClassAttributeViolation(string reason, Location? location)
        {
            Reason = reason;
            Location = location;
        }
    }
}
