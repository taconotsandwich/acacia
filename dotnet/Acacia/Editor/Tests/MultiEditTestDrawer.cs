using Acacia.Editor.Inspection;

namespace Acacia.Editor.Tests;

[CustomFieldDrawer(typeof(MultiEditTestAttribute))]
public sealed class MultiEditTestDrawer : FieldDrawer
{
    public override bool SupportsMultiEdit => true;
}
