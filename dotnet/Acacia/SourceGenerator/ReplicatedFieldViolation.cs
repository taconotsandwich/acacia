using System.Collections.Generic;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal sealed class ReplicatedFieldViolation
    {
        public string FieldName { get; }
        public string Reason { get; }
        public Location Location { get; }

        public ReplicatedFieldViolation(string fieldName, string reason, Location location)
        {
            FieldName = fieldName;
            Reason = reason;
            Location = location;
        }
    }
}
