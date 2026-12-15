using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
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
}
