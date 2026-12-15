using System.Collections.Generic;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal sealed class EnumMemberInfo
    {
        public string Name { get; }

        /// <summary>The member's constant as a JSON value, for the descriptor manifest.</summary>
        public string ValueJson { get; }

        public EnumMemberInfo(string name, string valueJson)
        {
            Name = name;
            ValueJson = valueJson;
        }
    }
}
