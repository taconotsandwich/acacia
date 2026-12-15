using System;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal sealed class NativeCollectionInitializerSite : IEquatable<NativeCollectionInitializerSite>
    {
        public string FieldName { get; }
        public Location Location { get; }

        public NativeCollectionInitializerSite(string fieldName, Location location)
        {
            FieldName = fieldName;
            Location = location;
        }

        public bool Equals(NativeCollectionInitializerSite? other)
        {
            if (other is null)
                return false;
            return FieldName == other.FieldName
                && Location.SourceSpan.Equals(other.Location.SourceSpan)
                && string.Equals(
                    Location.SourceTree?.FilePath,
                    other.Location.SourceTree?.FilePath,
                    StringComparison.Ordinal
                );
        }

        public override bool Equals(object? obj) => Equals(obj as NativeCollectionInitializerSite);

        public override int GetHashCode()
        {
            int hash = FieldName.GetHashCode();
            hash = hash * 31 + Location.SourceSpan.GetHashCode();
            hash = hash * 31 + (Location.SourceTree?.FilePath.GetHashCode() ?? 0);
            return hash;
        }
    }
}
