using System.Collections.Generic;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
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
            Dictionary<string, string> jsonParameters
        )
        {
            Kind = kind;
            Params = parameters;
            JsonParams = jsonParameters;
        }
    }
}
