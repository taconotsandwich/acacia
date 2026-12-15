// Roslyn incremental source generator that reads .acaciadata files with
// type = "InputActionMapAsset" and emits one controls struct per asset, named
// after the asset file, in the asset's `namespace` or the project namespace.
// The project's control schemes come from its input settings (.Schemes.cs).
// A server engine has no InputUser, so a server build gets each asset's
// FixedStep frames alone, which a ServerRpc can take.

using System.Collections.Generic;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    internal sealed class InputActionInfo
    {
        public string Name { get; }
        public string ActionType { get; }
        public string ValueType { get; }

        /// <summary>The action's `id` key, or null for "&lt;map key&gt;/&lt;name&gt;".</summary>
        public string? Key { get; }

        public InputActionInfo(string name, string actionType, string valueType, string? key)
        {
            Name = name;
            ActionType = actionType;
            ValueType = valueType;
            Key = key;
        }
    }
}
