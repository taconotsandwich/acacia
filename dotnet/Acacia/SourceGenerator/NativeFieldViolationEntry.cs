using System;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal sealed class NativeFieldViolationEntry : IEquatable<NativeFieldViolationEntry>
    {
        public string FieldName { get; }
        public string TypeName { get; }

        public NativeFieldViolationEntry(string fieldName, string typeName)
        {
            FieldName = fieldName;
            TypeName = typeName;
        }

        public bool Equals(NativeFieldViolationEntry? other)
        {
            if (other is null)
                return false;
            return FieldName == other.FieldName && TypeName == other.TypeName;
        }

        public override bool Equals(object? obj) => Equals(obj as NativeFieldViolationEntry);

        public override int GetHashCode() => FieldName.GetHashCode() ^ TypeName.GetHashCode();
    }
}
