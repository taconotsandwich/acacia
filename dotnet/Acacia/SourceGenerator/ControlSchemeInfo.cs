// The project's control schemes: `[input.schemes.<name>]` tables of
// settings/project/input.acaciadata, emitted once per project as ControlSchemes
// in the project namespace, in their declared order.

using System.Collections.Generic;
using System.Collections.Immutable;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    internal sealed class ControlSchemeInfo
    {
        public ControlSchemeInfo(string name) => Name = name;

        public string Name { get; }
        public bool IsDefault { get; set; }
    }
}
