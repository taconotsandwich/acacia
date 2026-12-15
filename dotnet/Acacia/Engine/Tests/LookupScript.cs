namespace Acacia.Engine.Tests;

// Top-level (non-`file`-scoped) so the BehaviourRegistrationGenerator can emit
// `script is Acacia.Engine.Tests.<Name>` and register a factory for each: the
// exact-script-type-id preference below only engages for registered script
// types. Two flat sibling scripts (neither a base of the other) let the base
// `AcaciaScript` query observe more than one assignable candidate without
// tripping the generator's type-pattern switch, which does not support a
// concrete script deriving from another concrete script.
internal sealed partial class LookupScript : AcaciaScript
{
}
