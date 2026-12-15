using System.Collections.Generic;

namespace Acacia.SourceGenerator
{
    internal sealed class AggregateFieldInfo
    {
        public string Name { get; }
        public IReadOnlyList<string> MemberPath { get; }
        public string TypeName { get; }
        public bool IsValueType { get; }

        public AggregateFieldInfo(
            string name,
            IReadOnlyList<string> memberPath,
            string typeName,
            bool isValueType)
        {
            Name = name;
            MemberPath = memberPath;
            TypeName = typeName;
            IsValueType = isValueType;
        }
    }
}
