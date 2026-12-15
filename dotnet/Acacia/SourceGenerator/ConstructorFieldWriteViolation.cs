using System;
using System.Collections.Generic;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal sealed class ConstructorFieldWriteViolation : IEquatable<ConstructorFieldWriteViolation>
    {
        public string ClassName { get; }
        public List<ConstructorFieldWriteSite> Sites { get; }

        public ConstructorFieldWriteViolation(string className, List<ConstructorFieldWriteSite> sites)
        {
            ClassName = className;
            Sites = sites;
        }

        public bool Equals(ConstructorFieldWriteViolation? other)
        {
            if (other is null)
                return false;
            if (ReferenceEquals(this, other))
                return true;
            if (ClassName != other.ClassName || Sites.Count != other.Sites.Count)
                return false;
            for (int i = 0; i < Sites.Count; i++)
            {
                if (!Sites[i].Equals(other.Sites[i]))
                    return false;
            }
            return true;
        }

        public override bool Equals(object? obj) => Equals(obj as ConstructorFieldWriteViolation);

        public override int GetHashCode()
        {
            int hash = ClassName.GetHashCode();
            foreach (ConstructorFieldWriteSite site in Sites)
                hash = hash * 31 + site.GetHashCode();
            return hash;
        }
    }
}
