namespace Acacia.Engine.Tests;

internal sealed partial class DispatchPacketApplicationSignalScript
    : AcaciaScript,
        IOnApplicationQuit,
        IOnApplicationFocusGained,
        IOnApplicationFocusLost
{
    internal static readonly List<string> Calls = new();

    public void OnApplicationQuit() => Calls.Add("quit");

    public void OnApplicationFocusGained() => Calls.Add("gained");

    public void OnApplicationFocusLost() => Calls.Add("lost");
}
