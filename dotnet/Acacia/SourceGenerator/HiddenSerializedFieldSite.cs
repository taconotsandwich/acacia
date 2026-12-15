using System;
using System.Linq;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Acacia.SourceGenerator
{
    internal sealed class HiddenSerializedFieldSite : IEquatable<HiddenSerializedFieldSite>
    {
        public string FieldName { get; }
        public string DeclaringType { get; }
        public string HidingType { get; }

        public HiddenSerializedFieldSite(string fieldName, string declaringType, string hidingType)
        {
            FieldName = fieldName;
            DeclaringType = declaringType;
            HidingType = hidingType;
        }

        public bool Equals(HiddenSerializedFieldSite? other) =>
            other is not null
            && FieldName == other.FieldName
            && DeclaringType == other.DeclaringType
            && HidingType == other.HidingType;

        public override bool Equals(object? obj) => Equals(obj as HiddenSerializedFieldSite);

        public override int GetHashCode() =>
            (FieldName.GetHashCode() * 31 + DeclaringType.GetHashCode()) * 31 + HidingType.GetHashCode();
    }
}
