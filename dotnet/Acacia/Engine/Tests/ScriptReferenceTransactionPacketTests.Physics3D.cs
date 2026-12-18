using Acacia.Engine.Physics3D;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class ScriptReferenceTransactionPacketTests
{
    [Fact]
    public void CollisionAndTriggerHandlersInitiateCompleteReferenceTransactions()
    {
        ScriptOwnerCache.EvictAll();
        Events.ClearForTests();
        EventBus<CollisionEvent3D>.Clear();
        EventBus<TriggerEvent3D>.Clear();
        var exchanges = new List<TransactionExchange>();
        ulong entityBits = 0x220;
        var handler = new PhysicsTransactionHandler(() =>
        {
            var exchange = new TransactionExchange([]);
            exchanges.Add(exchange);
            TestReference[] nodes = CreateNodes(1);
            ulong currentEntity = entityBits++;
            ScriptReferenceTransaction.Execute(
                Owner(currentEntity),
                Mutation(currentEntity, nodes),
                new ScriptPacketTransport(exchange)
            );
        });

        Events.SendTo(handler, default(CollisionEvent3D));
        Events.SendTo(handler, default(TriggerEvent3D));
        Events.Swap();

        Assert.Equal(1, handler.CollisionCount);
        Assert.Equal(1, handler.TriggerCount);
        Assert.True(handler.SawCurrent);
        Assert.Equal(2, exchanges.Count);
        Assert.All(exchanges, exchange =>
        {
            Assert.Equal(1, exchange.OpcodeCounts[ScriptPacketOpcode.Prepare]);
            Assert.Equal(1, exchange.OpcodeCounts[ScriptPacketOpcode.FetchPrepared]);
            Assert.Equal(1, exchange.OpcodeCounts[ScriptPacketOpcode.Commit]);
        });
        Assert.Null(AcaciaScript.Current);

        Events.ClearForTests();
        EventBus<CollisionEvent3D>.Clear();
        EventBus<TriggerEvent3D>.Clear();
        ScriptOwnerCache.EvictAll();
    }
}
