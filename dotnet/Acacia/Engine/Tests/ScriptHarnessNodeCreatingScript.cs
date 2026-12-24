namespace Acacia.Engine.Tests;

/// <summary>A script whose <c>Update</c> reaches the world by creating a node.</summary>
internal sealed partial class ScriptHarnessNodeCreatingScript : AcaciaScript, IUpdate
{
    internal int NodesCreated { get; private set; }

    public void Update()
    {
        World.CreateNode(NodeDimension.General);
        NodesCreated++;
    }
}
