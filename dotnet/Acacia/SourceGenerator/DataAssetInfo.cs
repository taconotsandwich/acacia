// Roslyn incremental source generator that discovers concrete AcaciaDataAsset
// subclasses and emits managed/native data type registration.

using System.Collections.Generic;

namespace Acacia.SourceGenerator
{
    internal sealed class DataAssetInfo
    {
        public string FullyQualifiedName { get; }
        public string CodeQualifiedName { get; }
        public string SimpleName { get; }

        /// <summary>The name the type registers under, which its files carry.</summary>
        public string TypeName { get; }

        public ulong TypeId { get; }
        public bool IsAbstract { get; }
        public List<DataFieldInfo> Fields { get; }
        public string? ProjectSettingsName { get; }

        public DataAssetInfo(
            string fullyQualifiedName,
            string codeQualifiedName,
            string simpleName,
            string typeName,
            ulong typeId,
            bool isAbstract,
            List<DataFieldInfo> fields,
            string? projectSettingsName
        )
        {
            FullyQualifiedName = fullyQualifiedName;
            CodeQualifiedName = codeQualifiedName;
            SimpleName = simpleName;
            TypeName = typeName;
            TypeId = typeId;
            IsAbstract = isAbstract;
            Fields = fields;
            ProjectSettingsName = projectSettingsName;
        }
    }
}
