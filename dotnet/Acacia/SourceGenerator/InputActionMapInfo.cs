// Roslyn incremental source generator that reads .acaciadata files with
// type = "InputActionMapAsset" and emits one controls struct per asset, named
// after the asset file, in the asset's `namespace` or the project namespace.
// The project's control schemes come from its input settings (.Schemes.cs).
// A server engine has no InputUser, so a server build gets each asset's
// FixedStep frames alone, which a ServerRpc can take.

using System.Collections.Generic;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    internal sealed class InputActionMapInfo
    {
        /// <summary>The asset's path, which orders the generated sources.</summary>
        public string Path { get; }

        /// <summary>The asset's file name without extension; names the controls struct.</summary>
        public string Name { get; }

        /// <summary>The asset's sanitized `namespace` key, or null for the project namespace.</summary>
        public string? Namespace { get; }
        public Dictionary<string, List<InputActionInfo>> Maps { get; }
        public IReadOnlyDictionary<string, string> MapKeys { get; }
        public IReadOnlyList<InputValueTypeInfo> ValueTypes { get; }

        public InputActionMapInfo(
            string path,
            string name,
            string? ns,
            Dictionary<string, List<InputActionInfo>> maps,
            IReadOnlyDictionary<string, string> mapKeys,
            IReadOnlyList<InputValueTypeInfo> valueTypes
        )
        {
            Path = path;
            Name = name;
            Namespace = ns;
            Maps = maps;
            MapKeys = mapKeys;
            ValueTypes = valueTypes;
        }
    }
}
