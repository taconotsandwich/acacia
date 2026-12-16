namespace Acacia.Editor;

internal sealed record GizmoDrawerDeclaration(
    string Component,
    string TypeName,
    string Method,
    bool Selected,
    bool NotSelected
);
