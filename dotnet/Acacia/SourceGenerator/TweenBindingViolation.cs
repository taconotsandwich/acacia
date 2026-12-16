// Roslyn incremental source generator that validates call sites to
// TweenBinding.Of<T>(...) and TweenBinding.OfColor<T>(...) at build time.
// The actual binding resolution happens at runtime via the cached
// expression walker; this generator's only job is to refuse to compile
// code whose selector targets a field of the wrong type.

using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal sealed class TweenBindingViolation : System.IEquatable<TweenBindingViolation>
    {
        public Location Location { get; }
        public string Message { get; }

        public TweenBindingViolation(Location location, string message)
        {
            Location = location;
            Message = message;
        }

        public bool Equals(TweenBindingViolation? other)
        {
            if (other is null)
                return false;
            if (ReferenceEquals(this, other))
                return true;
            return Message == other.Message && Location.Equals(other.Location);
        }

        public override bool Equals(object? obj) => Equals(obj as TweenBindingViolation);

        public override int GetHashCode()
        {
            unchecked
            {
                int hash = 17;
                hash = hash * 31 + Message.GetHashCode();
                hash = hash * 31 + Location.GetHashCode();
                return hash;
            }
        }
    }
}
