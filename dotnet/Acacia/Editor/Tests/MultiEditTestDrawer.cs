using Acacia.Editor.Inspection;

namespace Acacia.Editor.Tests;

[CustomFieldDrawer(typeof(MultiEditTestAttribute), SupportsMultiEdit = true)]
public sealed class MultiEditTestDrawer : FieldDrawer { }
