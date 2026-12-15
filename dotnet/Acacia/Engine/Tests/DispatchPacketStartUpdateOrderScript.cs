namespace Acacia.Engine.Tests;

internal sealed partial class DispatchPacketStartUpdateOrderScript : AcaciaScript, IStart, IUpdate
{
    internal static readonly List<string> Calls = new();

    internal string Name { get; set; } = string.Empty;

    public void Start() => Calls.Add($"{Name}.Start");

    public void Update() => Calls.Add($"{Name}.Update");
}
