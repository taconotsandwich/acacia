using System;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal sealed class NativeAggregateViolationSite : IEquatable<NativeAggregateViolationSite>
    {
        public string AggregatePath { get; }
        public string Message { get; }
        public bool IsInitializer { get; }
        public Location Location { get; }

        public NativeAggregateViolationSite(
            string aggregatePath,
            string message,
            bool isInitializer,
            Location location)
        {
            AggregatePath = aggregatePath;
            Message = message;
            IsInitializer = isInitializer;
            Location = location;
        }

        public bool Equals(NativeAggregateViolationSite? other)
        {
            if (other is null) return false;
            return AggregatePath == other.AggregatePath &&
                Message == other.Message &&
                IsInitializer == other.IsInitializer &&
                Location.SourceSpan.Equals(other.Location.SourceSpan) &&
                string.Equals(
                    Location.SourceTree?.FilePath,
                    other.Location.SourceTree?.FilePath,
                    StringComparison.Ordinal);
        }

        public override bool Equals(object? obj) => Equals(obj as NativeAggregateViolationSite);

        public override int GetHashCode()
        {
            int hash = AggregatePath.GetHashCode();
            hash = hash * 31 + Message.GetHashCode();
            hash = hash * 31 + IsInitializer.GetHashCode();
            hash = hash * 31 + Location.SourceSpan.GetHashCode();
            return hash;
        }
    }
}
