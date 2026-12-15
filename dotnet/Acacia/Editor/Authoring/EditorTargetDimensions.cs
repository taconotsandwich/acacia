namespace Acacia.Editor.Authoring;

[Flags]
public enum EditorTargetDimensions
{
    None = 0,
    General = 1,
    D2 = 2,
    D3 = 4,
    All = General | D2 | D3,
}
