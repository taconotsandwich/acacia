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
    internal sealed class InputValueFieldInfo
    {
        public InputValueFieldInfo(string name, string type)
        {
            Name = name;
            Type = type;
        }

        public string Name { get; }
        public string Type { get; }
    }
}
