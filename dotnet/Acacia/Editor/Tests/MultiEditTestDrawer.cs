using Acacia.Editor.Inspection;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

[CustomFieldDrawer(typeof(MultiEditTestAttribute))]
public sealed class MultiEditTestDrawer : FieldDrawer
{
    public override bool SupportsMultiEdit => true;
}
