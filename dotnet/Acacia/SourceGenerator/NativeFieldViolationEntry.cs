using System;

namespace Acacia.SourceGenerator
{
    internal sealed class NativeFieldViolationEntry : IEquatable<NativeFieldViolationEntry>
    {
        public string FieldName { get; }
        public string TypeName { get; }
        public string Reason { get; }

        public NativeFieldViolationEntry(string fieldName, string typeName, string reason)
        {
            FieldName = fieldName;
            TypeName = typeName;
            Reason = reason;
        }

        public bool Equals(NativeFieldViolationEntry? other)
        {
            if (other is null)
                return false;
            return FieldName == other.FieldName && TypeName == other.TypeName && Reason == other.Reason;
        }

        public override bool Equals(object? obj) => Equals(obj as NativeFieldViolationEntry);

        public override int GetHashCode()
        {
            unchecked
            {
                int hash = FieldName.GetHashCode();
                hash = (hash * 397) ^ TypeName.GetHashCode();
                return (hash * 397) ^ Reason.GetHashCode();
            }
        }
    }
}
