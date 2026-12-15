// Roslyn incremental source generator that reads .acaciadata files with
// type = "InputActionMapAsset" and emits one controls struct per asset, named
// after the asset file, in the asset's `namespace` or the project namespace.
// The project's control schemes come from its input settings (.Schemes.cs).
// A server engine has no InputUser, so a server build gets each asset's
// FixedStep frames alone, which a ServerRpc can take.

using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal sealed class InputValueTypeInfo
    {
        private readonly List<InputValueFieldInfo> _fields = new List<InputValueFieldInfo>();

        public InputValueTypeInfo(string name)
        {
            Name = name;
        }

        public string Name { get; }
        public IReadOnlyList<InputValueFieldInfo> Fields
        {
            get { return _fields; }
        }

        public void AddField(InputValueFieldInfo field)
        {
            if (!_fields.Any(f => f.Name == field.Name))
            {
                _fields.Add(field);
            }
        }
    }
}
