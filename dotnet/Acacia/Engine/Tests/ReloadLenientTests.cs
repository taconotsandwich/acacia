using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

public enum ReloadGaitBefore { Walk, Sprint }

public enum ReloadGaitAfter { Walk, Dash }

public interface IReloadPerk
{
}

[Serializable]
public sealed class ReloadKeptPerk : IReloadPerk
{
    public int Level;
}

/// <summary>Script state as the gameplay assembly declared it before a rebuild.</summary>
[Serializable]
public sealed class ReloadStateBefore
{
    public int Kept;
    public int Removed;
    public int Retyped;
    public int Stamina;
    public ReloadGaitBefore Gait;
    [Reference] public ITreeAbility? Perk;
    [Reference] public ITreeAbility? First;
    [Reference] public ITreeAbility? Second;
}

/// <summary>
/// The same state after the rebuild: <c>Removed</c> is gone, <c>Retyped</c> became a string,
/// <c>Stamina</c> was renamed <c>Endurance</c>, <c>Sprint</c> was renamed <c>Dash</c> and
/// <c>Perk</c> no longer accepts the implementation the snapshot names.
/// </summary>
[Serializable]
public sealed class ReloadStateAfter
{
    public int Kept;
    public string Retyped = "initial";
    [FormerlyNamed("Stamina")] public int Endurance = 1;
    public ReloadGaitAfter Gait = ReloadGaitAfter.Dash;
    [Reference] public IReloadPerk? Perk = new ReloadKeptPerk();
    [Reference] public ITreeAbility? First;
    [Reference] public ITreeAbility? Second;
}

/// <summary>Script state the snapshot stores at version 2.</summary>
[Serializable, Version(2)]
public sealed class ReloadNewerStateBefore
{
    public int Kept;
}

/// <summary>The same state after a rebuild that went back to version 1.</summary>
[Serializable]
public sealed class ReloadNewerStateAfter
{
    public int Kept = 5;
}

internal partial class ReloadMoverBefore : AcaciaScript
{
}

internal partial class ReloadMoverAfter : AcaciaScript
{
}

/// <summary>
/// A rebuild between reloads, end to end through <see cref="ReloadBridge"/>: the old
/// assembly's module writes the snapshot, the rebuilt assembly's module reads it into the
/// script the runtime recreated on the same entity. Generated script trees hold only bare
/// assets today (native storage keeps the other fields), so the modules here carry the
/// state the way the reload tests carry hand-written fields.
/// </summary>
[Collection(ScriptReloadCollection.Name)]
public class ReloadLenientTests
{
    private const string MoverName = "Game.ReloadMover";
    private const ulong EntityBits = 0x0000_0002_0000_0042;

    [Fact]
    public void Reload_DropsAFieldTheRebuildRemoved()
    {
        ReloadStateAfter state = Reload(before =>
        {
            before.Kept = 11;
            before.Removed = 9;
        });

        Assert.Equal(11, state.Kept);
    }

    [Fact]
    public void Reload_KeepsTheInitializerOfAFieldWhoseTypeChanged()
    {
        ReloadStateAfter state = Reload(before =>
        {
            before.Kept = 11;
            before.Retyped = 4;
        });

        Assert.Equal(11, state.Kept);
        Assert.Equal("initial", state.Retyped);
    }

    [Fact]
    public void Reload_MapsAFieldTheRebuildRenamed()
    {
        ReloadStateAfter state = Reload(before =>
        {
            before.Kept = 11;
            before.Stamina = 6;
        });

        Assert.Equal((11, 6), (state.Kept, state.Endurance));
    }

    [Fact]
    public void Reload_KeepsTheInitializerOfAnEnumWhoseMemberWasRenamed()
    {
        ReloadStateAfter state = Reload(before =>
        {
            before.Kept = 11;
            before.Gait = ReloadGaitBefore.Sprint;
        });

        Assert.Equal(11, state.Kept);
        Assert.Equal(ReloadGaitAfter.Dash, state.Gait);
    }

    [Fact]
    public void Reload_ReadsAReferenceWhoseImplementationWasRemovedAsNull()
    {
        ReloadStateAfter state = Reload(before =>
        {
            before.Kept = 11;
            before.Perk = new TreeDash { distance = 2f };
        });

        Assert.Equal(11, state.Kept);
        Assert.Null(state.Perk);
    }

    [Fact]
    public void Reload_KeepsSharedReferencesAndCycles()
    {
        ReloadStateAfter state = Reload(before =>
        {
            var head = new TreeChain { label = "head" };
            var tail = new TreeChain { label = "tail", next = head };
            head.next = tail;
            before.First = head;
            before.Second = tail;
        });

        var head = Assert.IsType<TreeChain>(state.First);
        var tail = Assert.IsType<TreeChain>(state.Second);
        Assert.Equal(("head", "tail"), (head.label, tail.label));
        Assert.Same(tail, head.next);
        Assert.Same(head, tail.next);
    }

    [Fact]
    public void Reload_KeepsTheInitializersOfAStateStoredAtANewerVersion()
    {
        ReloadNewerStateAfter state = Reload<ReloadNewerStateBefore, ReloadNewerStateAfter>(before => before.Kept = 11);

        Assert.Equal(5, state.Kept);
    }

    private static ReloadStateAfter Reload(Action<ReloadStateBefore> arrange) =>
        Reload<ReloadStateBefore, ReloadStateAfter>(arrange);

    /// <summary>
    /// Snapshots a <see cref="ReloadMoverBefore"/> holding a <typeparamref name="TBefore"/>
    /// through the bridge, swaps the old module for the rebuilt one as an assembly reload does,
    /// and reads the snapshot into the <typeparamref name="TAfter"/> of a fresh
    /// <see cref="ReloadMoverAfter"/> on the same entity.
    /// </summary>
    private static TAfter Reload<TBefore, TAfter>(Action<TBefore> arrange)
        where TBefore : class, new()
        where TAfter : class, new()
    {
        ScriptSerializer.ClearGeneratedBindings();
        try
        {
            var beforeState = new TBefore();
            Register<ReloadMoverBefore, TBefore>("BeforeRebuild", beforeState);
            ReloadMoverBefore before = Bind(new ReloadMoverBefore());
            arrange(beforeState);
            byte[] snapshot = SerializeThroughBridge();
            GC.KeepAlive(before);

            ScriptSerializer.ClearGeneratedBindings();
            var afterState = new TAfter();
            Register<ReloadMoverAfter, TAfter>("AfterRebuild", afterState);
            ReloadMoverAfter after = Bind(new ReloadMoverAfter());
            DeserializeThroughBridge(snapshot);
            GC.KeepAlive(after);
            return afterState;
        }
        finally
        {
            ScriptSerializer.ClearGeneratedBindings();
        }
    }

    private static void Register<TMover, TState>(string module, TState state)
        where TMover : AcaciaScript
        where TState : class =>
        ScriptSerializer.RegisterGeneratedModule(
            module,
            new[] { MoverName },
            _ => TreeSerializer.WriteTable(state),
            (_, table, mode) =>
            {
                TState value = state;
                TreeSerializer.ReadInto(ref value, table, mode);
            },
            script => script is TMover ? MoverName : null);

    private static T Bind<T>(T script) where T : AcaciaScript
    {
        script.Entity = new EntityRef(new Entity { Bits = EntityBits });
        return script;
    }

    private static unsafe byte[] SerializeThroughBridge()
    {
        delegate* unmanaged<byte**, int*, int> serialize = &ReloadBridge.SerializeAll;
        byte* buffer;
        int length;
        Assert.Equal(0, serialize(&buffer, &length));
        return new ReadOnlySpan<byte>(buffer, length).ToArray();
    }

    private static unsafe void DeserializeThroughBridge(byte[] snapshot)
    {
        delegate* unmanaged<byte*, int, int> deserialize = &ReloadBridge.DeserializeAll;
        fixed (byte* buffer = snapshot)
            Assert.Equal(0, deserialize(buffer, snapshot.Length));
    }
}
