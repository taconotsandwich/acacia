// The project's control schemes: `[input.schemes.<name>]` tables of
// settings/project/input.acaciadata, emitted once per project as ControlSchemes
// in the project namespace, in their declared order.

namespace Acacia.SourceGenerator
{
    internal sealed class ControlSchemeInfo
    {
        public ControlSchemeInfo(string name) => Name = name;

        public string Name { get; }
        public bool IsDefault { get; set; }
    }
}
