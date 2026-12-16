using System;
using System.Collections.Generic;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal sealed class InterfaceViolation : IEquatable<InterfaceViolation>
    {
        public string ClassName { get; }
        public List<InterfaceViolationEntry> Violations { get; }
        public Location Location { get; }

        public InterfaceViolation(string className, List<InterfaceViolationEntry> violations, Location location)
        {
            ClassName = className;
            Violations = violations;
            Location = location;
        }

        public bool Equals(InterfaceViolation? other)
        {
            if (other is null)
                return false;
            if (ReferenceEquals(this, other))
                return true;
            if (ClassName != other.ClassName)
                return false;
            if (Violations.Count != other.Violations.Count)
                return false;
            for (int i = 0; i < Violations.Count; i++)
            {
                if (!Violations[i].Equals(other.Violations[i]))
                    return false;
            }
            return true;
        }

        public override bool Equals(object? obj) => Equals(obj as InterfaceViolation);

        public override int GetHashCode()
        {
            int hash = ClassName.GetHashCode();
            foreach (var v in Violations)
            {
                hash = hash * 31 + v.GetHashCode();
            }
            return hash;
        }
    }
}
