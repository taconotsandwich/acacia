using System.Collections.Generic;

namespace Acacia.SourceGenerator
{
    internal sealed class ReferenceContractInfo
    {
        public string DeclaredType { get; }
        public IReadOnlyList<ReferenceImplementerInfo> Implementers { get; }

        public ReferenceContractInfo(
            string declaredType,
            IReadOnlyList<ReferenceImplementerInfo> implementers)
        {
            DeclaredType = declaredType;
            Implementers = implementers;
        }
    }
}
