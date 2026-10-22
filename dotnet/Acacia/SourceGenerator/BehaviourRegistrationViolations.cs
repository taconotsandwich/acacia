using System;
using System.Collections.Generic;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal sealed class PartialRequirementViolation : IEquatable<PartialRequirementViolation>
    {
        public string ClassName { get; }
        public List<string> FieldNames { get; }
        public Location Location { get; }

        public PartialRequirementViolation(string className, List<string> fieldNames, Location location)
        {
            ClassName = className;
            FieldNames = fieldNames;
            Location = location;
        }

        public bool Equals(PartialRequirementViolation? other)
        {
            if (other is null) return false;
            if (ReferenceEquals(this, other)) return true;
            if (ClassName != other.ClassName) return false;
            if (FieldNames.Count != other.FieldNames.Count) return false;
            for (int i = 0; i < FieldNames.Count; i++)
            {
                if (FieldNames[i] != other.FieldNames[i]) return false;
            }
            return true;
        }

        public override bool Equals(object? obj) => Equals(obj as PartialRequirementViolation);

        public override int GetHashCode()
        {
            int hash = ClassName.GetHashCode();
            foreach (string fieldName in FieldNames)
            {
                hash = hash * 31 + fieldName.GetHashCode();
            }
            return hash;
        }
    }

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
            if (other is null) return false;
            if (ReferenceEquals(this, other)) return true;
            return ClassName == other.ClassName;
        }

        public override bool Equals(object? obj) => Equals(obj as UnsupportedScriptShapeViolation);

        public override int GetHashCode() => ClassName.GetHashCode();
    }

    internal readonly struct FieldDefaultInfo
    {
        public bool HasInitializer { get; }
        public string DefaultValueJson { get; }
        public string? DescriptorDefaultValueJson { get; }

        public FieldDefaultInfo(
            bool hasInitializer,
            string defaultValueJson,
            string? descriptorDefaultValueJson)
        {
            HasInitializer = hasInitializer;
            DefaultValueJson = defaultValueJson;
            DescriptorDefaultValueJson = descriptorDefaultValueJson;
        }
    }

    internal sealed class AggregateLeafInfo
    {
        public IReadOnlyList<string> RelativePath { get; }
        public IFieldSymbol Field { get; }
        public SerializableFieldInfo FieldInfo { get; }

        public AggregateLeafInfo(
            IReadOnlyList<string> relativePath,
            IFieldSymbol field,
            SerializableFieldInfo fieldInfo)
        {
            RelativePath = relativePath;
            Field = field;
            FieldInfo = fieldInfo;
        }
    }

    internal sealed class ConstructorFieldWriteViolation : IEquatable<ConstructorFieldWriteViolation>
    {
        public string ClassName { get; }
        public List<ConstructorFieldWriteSite> Sites { get; }

        public ConstructorFieldWriteViolation(
            string className,
            List<ConstructorFieldWriteSite> sites)
        {
            ClassName = className;
            Sites = sites;
        }

        public bool Equals(ConstructorFieldWriteViolation? other)
        {
            if (other is null) return false;
            if (ReferenceEquals(this, other)) return true;
            if (ClassName != other.ClassName || Sites.Count != other.Sites.Count) return false;
            for (int i = 0; i < Sites.Count; i++)
            {
                if (!Sites[i].Equals(other.Sites[i])) return false;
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

    internal sealed class ConstructorFieldWriteSite : IEquatable<ConstructorFieldWriteSite>
    {
        public string FieldName { get; }
        public Location Location { get; }

        public ConstructorFieldWriteSite(string fieldName, Location location)
        {
            FieldName = fieldName;
            Location = location;
        }

        public bool Equals(ConstructorFieldWriteSite? other)
        {
            if (other is null) return false;
            return FieldName == other.FieldName &&
                Location.SourceSpan.Equals(other.Location.SourceSpan) &&
                string.Equals(
                    Location.SourceTree?.FilePath,
                    other.Location.SourceTree?.FilePath,
                    StringComparison.Ordinal);
        }

        public override bool Equals(object? obj) => Equals(obj as ConstructorFieldWriteSite);

        public override int GetHashCode()
        {
            int hash = FieldName.GetHashCode();
            hash = hash * 31 + Location.SourceSpan.GetHashCode();
            hash = hash * 31 + (Location.SourceTree?.FilePath.GetHashCode() ?? 0);
            return hash;
        }
    }

    internal sealed class NativeCollectionInitializerViolation : IEquatable<NativeCollectionInitializerViolation>
    {
        public string ClassName { get; }
        public List<NativeCollectionInitializerSite> Sites { get; }

        public NativeCollectionInitializerViolation(
            string className,
            List<NativeCollectionInitializerSite> sites)
        {
            ClassName = className;
            Sites = sites;
        }

        public bool Equals(NativeCollectionInitializerViolation? other)
        {
            if (other is null) return false;
            if (ReferenceEquals(this, other)) return true;
            if (ClassName != other.ClassName || Sites.Count != other.Sites.Count) return false;
            for (int i = 0; i < Sites.Count; i++)
            {
                if (!Sites[i].Equals(other.Sites[i])) return false;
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
            if (other is null) return false;
            return FieldName == other.FieldName &&
                Location.SourceSpan.Equals(other.Location.SourceSpan) &&
                string.Equals(
                    Location.SourceTree?.FilePath,
                    other.Location.SourceTree?.FilePath,
                    StringComparison.Ordinal);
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

    internal sealed class AggregateRoleInfo
    {
        public string Name { get; }
        public INamedTypeSymbol Type { get; }

        public AggregateRoleInfo(string name, INamedTypeSymbol type)
        {
            Name = name;
            Type = type;
        }
    }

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
            if (other is null) return false;
            if (ReferenceEquals(this, other)) return true;
            if (ClassName != other.ClassName || Sites.Count != other.Sites.Count) return false;
            for (int i = 0; i < Sites.Count; i++)
            {
                if (!Sites[i].Equals(other.Sites[i])) return false;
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

    internal sealed class SerializableTypeInfo
    {
        public string CodeTypeName { get; }
        public List<SerializableFieldInfo> SubFields { get; }

        public SerializableTypeInfo(string codeTypeName, List<SerializableFieldInfo> subFields)
        {
            CodeTypeName = codeTypeName;
            SubFields = subFields;
        }
    }

    internal sealed class FieldAttributeData
    {
        public string Kind { get; }

        /// <summary>Each constructor argument as a C# literal, for the generated field metadata.</summary>
        public Dictionary<string, string> Params { get; }

        /// <summary>Each constructor argument as a JSON value, for the descriptor manifest.</summary>
        public Dictionary<string, string> JsonParams { get; }

        public FieldAttributeData(
            string kind,
            Dictionary<string, string> parameters,
            Dictionary<string, string> jsonParameters)
        {
            Kind = kind;
            Params = parameters;
            JsonParams = jsonParameters;
        }
    }
}
