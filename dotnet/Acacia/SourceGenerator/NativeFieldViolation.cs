using System;
using System.Collections.Generic;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal sealed class NativeFieldViolation : IEquatable<NativeFieldViolation>
    {
        public string ClassName { get; }
        public List<NativeFieldViolationEntry> Fields { get; }
        public Location Location { get; }

        public NativeFieldViolation(string className, List<NativeFieldViolationEntry> fields, Location location)
        {
            ClassName = className;
            Fields = fields;
            Location = location;
        }

        public bool Equals(NativeFieldViolation? other)
        {
            if (other is null)
                return false;
            if (ReferenceEquals(this, other))
                return true;
            if (ClassName != other.ClassName)
                return false;
            if (Fields.Count != other.Fields.Count)
                return false;
            for (int i = 0; i < Fields.Count; i++)
            {
                if (!Fields[i].Equals(other.Fields[i]))
                    return false;
            }
            return true;
        }

        public override bool Equals(object? obj) => Equals(obj as NativeFieldViolation);

        public override int GetHashCode()
        {
            int hash = ClassName.GetHashCode();
            foreach (var f in Fields)
            {
                hash = hash * 31 + f.GetHashCode();
            }
            return hash;
        }
    }
}
