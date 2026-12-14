using Acacia.Engine;

namespace ScriptTestAssembly;

public sealed partial class SelfDestroyLifecycleScript :
    AcaciaScript,
    IAwake,
    IOnEnable,
    IStart,
    IUpdate,
    IOnDisable,
    IOnDestroy
{
    public string TracePath = "";
    private int _updateCount;

    private void Record(byte eventCode)
    {
        if (string.IsNullOrEmpty(TracePath))
            return;
        using FileStream stream = new(
            TracePath,
            FileMode.Append,
            FileAccess.Write,
            FileShare.Read);
        stream.WriteByte(eventCode);
        stream.Flush(flushToDisk: true);
    }

    public void Awake() => Record(1);

    public void OnEnable() => Record(2);

    public void Start() => Record(3);

    public void Update()
    {
        _updateCount++;
        Record((byte)(3 + _updateCount));
        if (_updateCount == 2)
            Node.Destroy();
    }

    public void OnDisable() => Record(6);

    public void OnDestroy() => Record(7);
}
