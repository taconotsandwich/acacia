using System;
using System.Collections.Generic;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal sealed class NativeCollectionInitializerViolation : IEquatable<NativeCollectionInitializerViolation>
    {
        public string ClassName { get; }
        public List<NativeCollectionInitializerSite> Sites { get; }

        public NativeCollectionInitializerViolation(string className, List<NativeCollectionInitializerSite> sites)
        {
            ClassName = className;
            Sites = sites;
        }

        public bool Equals(NativeCollectionInitializerViolation? other)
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

        public override bool Equals(object? obj) => Equals(obj as NativeCollectionInitializerViolation);

        public override int GetHashCode()
        {
            int hash = ClassName.GetHashCode();
            foreach (NativeCollectionInitializerSite site in Sites)
                hash = hash * 31 + site.GetHashCode();
            return hash;
        }
    }
}
