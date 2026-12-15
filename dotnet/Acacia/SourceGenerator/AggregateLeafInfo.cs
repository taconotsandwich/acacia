using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal sealed class AggregateLeafInfo
    {
        /// <summary>The fields from the aggregate root down to this leaf, the leaf last.</summary>
        public IReadOnlyList<IFieldSymbol> PathFields { get; }
        public IReadOnlyList<string> RelativePath { get; }
        public IFieldSymbol Field { get; }
        public SerializableFieldInfo FieldInfo { get; }

        public AggregateLeafInfo(
            IReadOnlyList<IFieldSymbol> pathFields,
            SerializableFieldInfo fieldInfo)
        {
            PathFields = pathFields;
            RelativePath = pathFields.Select(field => field.Name).ToArray();
            Field = pathFields[pathFields.Count - 1];
            FieldInfo = fieldInfo;
        }
    }
}
