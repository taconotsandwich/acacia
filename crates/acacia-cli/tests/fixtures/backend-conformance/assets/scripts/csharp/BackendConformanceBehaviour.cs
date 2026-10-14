using Acacia.Engine;

namespace BackendConformance;

public sealed class BackendConformanceBehaviour : AcaciaScript, IStart, IUpdate, IOnDestroy
{
    public void Start()
    {
        string role = Environment.GetEnvironmentVariable("ACACIA_CONFORMANCE_ROLE") ?? "";
        switch (role)
        {
            case "server":
                ConformanceServerRole.Start();
                break;
            case "client":
                ConformanceClientRole.Start();
                break;
            case "runtime-client":
                ConformanceRuntimeClientRole.Start();
                break;
            case "runtime-native-client":
                break;
            default:
                throw new InvalidOperationException(
                    "ACACIA_CONFORMANCE_ROLE must be 'server', 'client', 'runtime-client', or 'runtime-native-client'.");
        }
    }

    public void Update()
    {
        ConformanceServerRole.Update();
        ConformanceClientRole.Update();
        ConformanceRuntimeClientRole.Update();
    }

    public void OnDestroy()
    {
        ConformanceServerRole.Stop();
        ConformanceClientRole.Stop();
        ConformanceRuntimeClientRole.Stop();
    }
}
