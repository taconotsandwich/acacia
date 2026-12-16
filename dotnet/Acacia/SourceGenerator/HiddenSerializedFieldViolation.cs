using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal sealed class HiddenSerializedFieldViolation : IEquatable<HiddenSerializedFieldViolation>
    {
        public string ClassName { get; }
        public IReadOnlyList<HiddenSerializedFieldSite> Sites { get; }
        public Location Location { get; }

        public HiddenSerializedFieldViolation(
            string className,
            IReadOnlyList<HiddenSerializedFieldSite> sites,
            Location location
        )
        {
            ClassName = className;
            Sites = sites;
            Location = location;
        }

        public bool Equals(HiddenSerializedFieldViolation? other) =>
            other is not null
            && ClassName == other.ClassName
            && Location.Equals(other.Location)
            && Sites.SequenceEqual(other.Sites);

        public override bool Equals(object? obj) => Equals(obj as HiddenSerializedFieldViolation);

        public override int GetHashCode() => ClassName.GetHashCode();
    }
}
