// Roslyn incremental source generator that discovers concrete AcaciaDataAsset
// subclasses and emits managed/native data type registration.

using System.Collections.Generic;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    internal sealed class DataAssetInfo
    {
        public string FullyQualifiedName { get; }
        public string CodeQualifiedName { get; }
        public string SimpleName { get; }
        public ulong TypeId { get; }
        public bool IsAbstract { get; }
        public List<DataFieldInfo> Fields { get; }
        public string? ProjectSettingsName { get; }

        public DataAssetInfo(
            string fullyQualifiedName,
            string codeQualifiedName,
            string simpleName,
            ulong typeId,
            bool isAbstract,
            List<DataFieldInfo> fields,
            string? projectSettingsName
        )
        {
            FullyQualifiedName = fullyQualifiedName;
            CodeQualifiedName = codeQualifiedName;
            SimpleName = simpleName;
            TypeId = typeId;
            IsAbstract = isAbstract;
            Fields = fields;
            ProjectSettingsName = projectSettingsName;
        }
    }
}
