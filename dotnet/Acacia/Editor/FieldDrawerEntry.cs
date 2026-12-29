namespace Acacia.Editor;

internal sealed record FieldDrawerEntry(
    string Attribute,
    string DrawerType,
    Func<Inspection.FieldDrawer> Create,
    bool SupportsMultiEdit = false
);
