namespace Acacia.Engine.Tests;

// Speed and Title live in native storage across a reload, so the script's tree holds
// only the bare assets, the private one through an accessor. A data asset field is
// rejected on scripts (ACASER001), so the data asset below is read through the helper.
internal partial class TreeScriptRoot : AcaciaScript
{
#pragma warning disable CS0649 // Native-backed: the engine binds them, nothing here assigns them.
    public float Speed;
    public string Title = "";
#pragma warning restore CS0649
    public TreeScriptAsset? Icon;

    [SerializeField]
    private TreeScriptAsset? _backup;

    internal TreeScriptAsset? Backup
    {
        get => _backup;
        set => _backup = value;
    }
}
