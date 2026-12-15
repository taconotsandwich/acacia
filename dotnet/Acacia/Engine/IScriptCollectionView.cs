namespace Acacia.Engine;

/// <summary>A live collection view over a script or reference field, which can be null.</summary>
internal interface IScriptCollectionView
{
    /// <summary>Whether the field the view reads is null.</summary>
    bool IsFieldNull { get; }
}
