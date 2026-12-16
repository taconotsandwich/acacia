namespace Acacia.Editor.Inspection;

/// <summary>
/// The <see cref="FieldDrawer"/> a session uses for one inspector attribute, by descriptor key,
/// the level (<c>engine</c>, <c>package</c> or <c>project</c>) that declares it, and whether it
/// supports multi-edit.
/// </summary>
internal sealed record FieldDrawerDeclaration(
    string Attribute,
    string DrawerType,
    string Level,
    bool SupportsMultiEdit
);
