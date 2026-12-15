using System.Collections.Generic;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    /// <summary>A class attribute whose arguments the script cannot carry.</summary>
    /// <summary>
    /// One <c>[RequireComponent]</c> of a script: the descriptor key of what it
    /// names and, when that is a script, its type id.
    /// </summary>
    internal sealed class RequiredComponentInfo
    {
        public string DescriptorKey { get; }
        public ulong? ScriptTypeId { get; }

        public RequiredComponentInfo(string descriptorKey, ulong? scriptTypeId)
        {
            DescriptorKey = descriptorKey;
            ScriptTypeId = scriptTypeId;
        }
    }
}
