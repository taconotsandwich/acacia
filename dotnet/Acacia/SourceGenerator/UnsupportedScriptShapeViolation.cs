using System;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal sealed class UnsupportedScriptShapeViolation : IEquatable<UnsupportedScriptShapeViolation>
    {
        public string ClassName { get; }
        public Location Location { get; }

        public UnsupportedScriptShapeViolation(string className, Location location)
        {
            ClassName = className;
            Location = location;
        }

        public bool Equals(UnsupportedScriptShapeViolation? other)
        {
            if (other is null)
                return false;
            if (ReferenceEquals(this, other))
                return true;
            return ClassName == other.ClassName;
        }

        public override bool Equals(object? obj) => Equals(obj as UnsupportedScriptShapeViolation);

        public override int GetHashCode() => ClassName.GetHashCode();
    }
}
