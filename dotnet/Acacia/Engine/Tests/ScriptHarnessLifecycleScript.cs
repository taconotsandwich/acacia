namespace Acacia.Engine.Tests;

/// <summary>A script that records each lifecycle callback it receives, with its name, in a shared log.</summary>
internal sealed partial class ScriptHarnessLifecycleScript
    : AcaciaScript,
        IAwake,
        IOnEnable,
        IStart,
        IUpdate,
        IFixedUpdate,
        ILateUpdate,
        IOnDisable,
        IOnDestroy,
        IOnApplicationQuit,
        IOnApplicationFocusGained,
        IOnApplicationFocusLost,
        IOnApplicationSuspended,
        IOnApplicationResumed,
        IOnLowMemory
{
    internal List<string> Log { get; set; } = new();

    internal string Label { get; set; } = string.Empty;

    internal float UpdateDeltaTime { get; private set; }

    internal float FixedUpdateDeltaTime { get; private set; }

    public void Awake() => Record(nameof(Awake));

    public void OnEnable() => Record(nameof(OnEnable));

    public void Start() => Record(nameof(Start));

    public void Update()
    {
        UpdateDeltaTime = Time.DeltaTime;
        Record(nameof(Update));
    }

    public void FixedUpdate()
    {
        FixedUpdateDeltaTime = Time.FixedDeltaTime;
        Record(nameof(FixedUpdate));
    }

    public void LateUpdate() => Record(nameof(LateUpdate));

    public void OnDisable() => Record(nameof(OnDisable));

    public void OnDestroy() => Record(nameof(OnDestroy));

    public void OnApplicationQuit() => Record(nameof(OnApplicationQuit));

    public void OnApplicationFocusGained() => Record(nameof(OnApplicationFocusGained));

    public void OnApplicationFocusLost() => Record(nameof(OnApplicationFocusLost));

    public void OnApplicationSuspended() => Record(nameof(OnApplicationSuspended));

    public void OnApplicationResumed() => Record(nameof(OnApplicationResumed));

    public void OnLowMemory() => Record(nameof(OnLowMemory));

    private void Record(string callback)
    {
        lock (Log)
            Log.Add(Label.Length == 0 ? callback : $"{Label}.{callback}");
    }
}
