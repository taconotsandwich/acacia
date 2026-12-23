namespace Acacia.Engine.Tests;

internal sealed partial class DispatchPacketApplicationSignalScript
    : AcaciaScript,
        IOnApplicationQuit,
        IOnApplicationFocusGained,
        IOnApplicationFocusLost,
        IOnApplicationSuspended,
        IOnApplicationResumed,
        IOnLowMemory
{
    internal static readonly List<string> Calls = new();

    public void OnApplicationQuit() => Calls.Add("quit");

    public void OnApplicationFocusGained() => Calls.Add("gained");

    public void OnApplicationFocusLost() => Calls.Add("lost");

    public void OnApplicationSuspended() => Calls.Add("suspended");

    public void OnApplicationResumed() => Calls.Add("resumed");

    public void OnLowMemory() => Calls.Add("low memory");
}
