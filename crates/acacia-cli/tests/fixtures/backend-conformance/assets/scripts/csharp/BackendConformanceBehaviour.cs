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
#if ACACIA_SERVER
                ConformanceServerRole.Start();
                break;
#else
                throw new InvalidOperationException("The 'server' role needs a server build.");
#endif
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
#if ACACIA_SERVER
        ConformanceServerRole.Update();
#endif
        ConformanceClientRole.Update();
        ConformanceRuntimeClientRole.Update();
    }

    public void OnDestroy()
    {
#if ACACIA_SERVER
        ConformanceServerRole.Stop();
#endif
        ConformanceClientRole.Stop();
        ConformanceRuntimeClientRole.Stop();
    }
}
