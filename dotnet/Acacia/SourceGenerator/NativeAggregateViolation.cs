using System;
using System.Collections.Generic;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal sealed class NativeAggregateViolation : IEquatable<NativeAggregateViolation>
    {
        public string ClassName { get; }
        public List<NativeAggregateViolationSite> Sites { get; }

        public NativeAggregateViolation(string className, List<NativeAggregateViolationSite> sites)
        {
            ClassName = className;
            Sites = sites;
        }

        public bool Equals(NativeAggregateViolation? other)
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

        public override bool Equals(object? obj) => Equals(obj as NativeAggregateViolation);

        public override int GetHashCode()
        {
            int hash = ClassName.GetHashCode();
            foreach (NativeAggregateViolationSite site in Sites)
                hash = hash * 31 + site.GetHashCode();
            return hash;
        }
    }
}
