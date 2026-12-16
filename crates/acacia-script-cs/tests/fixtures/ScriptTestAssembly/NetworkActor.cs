using System.Runtime.InteropServices;
using Acacia.Engine;
using Acacia.Engine.Networking;

namespace ScriptTestAssembly;

[NetworkContract("Acacia.Test.Actor")]
public partial class NetworkActor : AcaciaScript, IAwake, IUpdate
{
    [Replicated(predict: true)] public int Health = 5;
    [Replicated(predict: true, interpolate: true)] public float Position;
    public string LocalLabel = "constructor-default";

    public int AwakeHealth { get; private set; }
    public string? AwakeLabel { get; private set; }
    public int UpdateHealth { get; private set; }

    [ServerRpc(Predict = true)]
    private void ApplyInput(RpcContext context, int health)
    {
        Health = context.Phase == RpcPhase.Authority ? Math.Min(health, 60) : health;
        LastInputPhase = context.Phase;
    }

    internal RpcPhase LastInputPhase;

    internal EntityRef LastTarget;

    [ServerRpc]
    private void Target(EntityRef target) => LastTarget = target;

    [ClientRpc]
    private void ShowTarget(EntityRef target) => LastTarget = target;

    public float UpdatePosition { get; private set; }

    public void Update()
    {
        UpdateHealth = Health;
        UpdatePosition = Position;
    }

    public void Awake()
    {
        AwakeHealth = Health;
        AwakeLabel = LocalLabel;
    }
}

public static class NetworkActorProbe
{
    [UnmanagedCallersOnly]
    public static int RegisterNetworkActor(ulong typeId, ulong layout, ushort callbacks)
    {
        try
        {
            ScriptThread.MarkCurrent();
            GeneratedRuntimeBootstrap.Initialize();
            ScriptRuntime.BeginScriptRegistration();
            ScriptRuntime.RegisterScript(typeId, layout, typeof(NetworkActor).FullName!, callbacks);
            ScriptRuntime.CommitScriptRegistration();
            return 0;
        }
        catch (Exception error)
        {
            Console.Error.WriteLine(error);
            return -1;
        }
    }

    [UnmanagedCallersOnly]
    public static int VerifyClock(ulong tick, double elapsed)
    {
        try
        {
            ScriptThread.MarkCurrent();
            if (!Network.TryGetTime(ConnectionId.None, out NetworkTime time)) return 1;
            return time.ServerTick == tick && time.ServerElapsed == elapsed
                && time.FixedDeltaTime > 0 && time.RoundTripTime == 0
                && time.SampleAge == 0 && time.EstimatedServerElapsed == elapsed ? 0 : 2;
        }
        catch (Exception error)
        {
            Console.Error.WriteLine(error);
            return -1;
        }
    }

    [UnmanagedCallersOnly]
    public static int SendInput(ulong handle, int health)
    {
        try
        {
            ScriptThread.MarkCurrent();
            var actor = (NetworkActor)MarshalHelper.GetBehaviour(handle)!;
            actor.SendApplyInput(health);
            return 0;
        }
        catch (Exception error)
        {
            Console.Error.WriteLine(error);
            return -1;
        }
    }

    [UnmanagedCallersOnly]
    public static int SetPosition(ulong handle, float position)
    {
        try
        {
            ScriptThread.MarkCurrent();
            ((NetworkActor)MarshalHelper.GetBehaviour(handle)!).Position = position;
            return 0;
        }
        catch (Exception error)
        {
            Console.Error.WriteLine(error);
            return -1;
        }
    }

    [UnmanagedCallersOnly]
    public static int VerifyPosition(ulong handle, float minimum, float maximum)
    {
        try
        {
            ScriptThread.MarkCurrent();
            var actor = (NetworkActor)MarshalHelper.GetBehaviour(handle)!;
            if (actor.Position >= minimum && actor.Position <= maximum
                && actor.UpdatePosition == actor.Position) return 0;
            Console.Error.WriteLine($"Position mismatch: field={actor.Position}, update={actor.UpdatePosition}, expected=[{minimum},{maximum}]");
            return 1;
        }
        catch (Exception error)
        {
            Console.Error.WriteLine(error);
            return -1;
        }
    }

    [UnmanagedCallersOnly]
    public static int VerifyInput(ulong handle, int health, uint phase)
    {
        try
        {
            ScriptThread.MarkCurrent();
            var actor = (NetworkActor)MarshalHelper.GetBehaviour(handle)!;
            if (actor.Health == health && (uint)actor.LastInputPhase == phase) return 0;
            Console.Error.WriteLine($"Input mismatch: health={actor.Health} expected={health}, phase={actor.LastInputPhase} expected={phase}");
            return 1;
        }
        catch (Exception error)
        {
            Console.Error.WriteLine(error);
            return -1;
        }
    }

    /// <summary>Sends ShowTarget to every client: 0 when sent, 2 when the entity cannot be sent.</summary>
    [UnmanagedCallersOnly]
    public static int SendShowTarget(ulong handle, ulong entityBits)
    {
        try
        {
            ScriptThread.MarkCurrent();
            var actor = (NetworkActor)MarshalHelper.GetBehaviour(handle)!;
            actor.SendShowTarget(new EntityRef(new Entity { Bits = entityBits }));
            return 0;
        }
        catch (InvalidOperationException error) when (error.Message.Contains("has no network identity", StringComparison.Ordinal))
        {
            return 2;
        }
        catch (Exception error)
        {
            Console.Error.WriteLine(error);
            return -1;
        }
    }

    [UnmanagedCallersOnly]
    public static int VerifyTarget(ulong handle, ulong entityBits)
    {
        try
        {
            ScriptThread.MarkCurrent();
            var actor = (NetworkActor)MarshalHelper.GetBehaviour(handle)!;
            var expected = new EntityRef(new Entity { Bits = entityBits });
            if (actor.LastTarget == expected && actor.LastTarget.IsAlive) return 0;
            Console.Error.WriteLine($"Target mismatch: received={actor.LastTarget} expected={expected}");
            return 1;
        }
        catch (Exception error)
        {
            Console.Error.WriteLine(error);
            return -1;
        }
    }

    [UnmanagedCallersOnly]
    public static ulong Create()
    {
        GeneratedRuntimeBootstrap.Initialize();
        return MarshalHelper.Alloc(new NetworkActor());
    }

    [UnmanagedCallersOnly]
    public static int SetState(ulong handle, int health)
    {
        try
        {
            ScriptThread.MarkCurrent();
            var actor = (NetworkActor)MarshalHelper.GetBehaviour(handle)!;
            actor.Health = health;
            actor.LocalLabel = "server-private";
            return 0;
        }
        catch (Exception error)
        {
            Console.Error.WriteLine(error);
            return -1;
        }
    }

    [UnmanagedCallersOnly]
    public static int Verify(ulong handle, int health, int awakeHealth)
    {
        try
        {
            ScriptThread.MarkCurrent();
            var actor = (NetworkActor)MarshalHelper.GetBehaviour(handle)!;
            return (actor.Health == health ? 0 : 1)
                | (actor.AwakeHealth == awakeHealth ? 0 : 2)
                | (actor.LocalLabel == "asset-private" ? 0 : 4)
                | (actor.AwakeLabel == "asset-private" ? 0 : 8)
                | (actor.UpdateHealth == health ? 0 : 16);
        }
        catch (Exception error)
        {
            Console.Error.WriteLine(error);
            return -1;
        }
    }
}
