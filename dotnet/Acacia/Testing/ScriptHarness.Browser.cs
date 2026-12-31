using Acacia.Engine;

namespace Acacia.Testing;

// The harness in a browser build: a browser engine has none of the exports a harness
// world calls, so no harness can be made and every member refuses.
public sealed partial class ScriptHarness
{
    private const string UnsupportedMessage =
        "ScriptHarness is not supported in a browser build: a browser engine has no script harness. "
        + "Run the tests that use it against a native engine.";

    public ScriptHarness() => throw Unsupported();

    public Node Spawn() => throw Unsupported();

    public void InsertResource(string name, IReadOnlyDictionary<string, object> fields) => throw Unsupported();

    public void Attach<T>(Node node, T script)
        where T : AcaciaScript => throw Unsupported();

    public void SetDeltaTime(float deltaTime) => throw Unsupported();

    public void SetUnscaledDeltaTime(float unscaledDeltaTime) => throw Unsupported();

    public void SetFixedDeltaTime(float fixedDeltaTime) => throw Unsupported();

    public void Update() => throw Unsupported();

    public void FixedUpdate() => throw Unsupported();

    public void LateUpdate() => throw Unsupported();

    public void OnApplicationQuit() => throw Unsupported();

    public void OnApplicationFocusGained() => throw Unsupported();

    public void OnApplicationFocusLost() => throw Unsupported();

    public void OnApplicationSuspended() => throw Unsupported();

    public void OnApplicationResumed() => throw Unsupported();

    public void OnLowMemory() => throw Unsupported();

    public void Destroy(Node node) => throw Unsupported();

    public void Dispose() => throw Unsupported();

    internal static PlatformNotSupportedException Unsupported() => new(UnsupportedMessage);
}
