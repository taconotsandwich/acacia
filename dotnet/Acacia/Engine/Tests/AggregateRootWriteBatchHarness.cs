using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Tests;

internal sealed class AggregateRootWriteBatchHarness : AcaciaScript
{
    internal IReadOnlyList<ScriptBatchFieldWrite> BuildFixedAndString() =>
        RunOnScriptThread(() =>
        {
            AggregateRootWriteBatch batch = BeginAggregateRootWrite();
            batch.StageValue(11, "Stats.Count", 6, 1, 42);
            batch.StageString(12, "Stats.Name", "ok");
            return batch.FinishPacketWrites();
        });

    internal void StageInvalidUnicode() =>
        RunOnScriptThread(() =>
        {
            AggregateRootWriteBatch batch = BeginAggregateRootWrite();
            batch.StageString(12, "Stats.Name", "\ud800");
        });

    internal void StageCustomComparer() =>
        RunOnScriptThread(() =>
        {
            AggregateRootWriteBatch batch = BeginAggregateRootWrite();
            batch.StageValue(11, "Stats.Count", 0, 1, 99);
            var value = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase) { ["a"] = 1 };
            batch.StageDictionaryValue(13, "Stats.Lookup", 16, 1, value);
        });

    internal void StageOffsetOverflow() =>
        RunOnScriptThread(() =>
        {
            AggregateRootWriteBatch batch = BeginAggregateRootWrite();
            batch.StageValue(11, "Stats.Count", ushort.MaxValue + 1, 1, 42);
        });

    internal void StageCodecFailure() =>
        RunOnScriptThread(() =>
        {
            AggregateRootWriteBatch batch = BeginAggregateRootWrite();
            batch.StageArrayAggregate<int>(14, "Stats.Values", [1], _ =>
                throw new InvalidOperationException("codec failed")
            );
        });

    internal void StageDuplicateField() =>
        RunOnScriptThread(() =>
        {
            AggregateRootWriteBatch batch = BeginAggregateRootWrite();
            batch.StageString(12, "Stats.Name", "first");
            batch.StageString(12, "Stats.Name", "second");
        });

    private static void RunOnScriptThread(Action action) =>
        RunOnScriptThread(() =>
        {
            action();
            return true;
        });

    private static T RunOnScriptThread<T>(Func<T> action)
    {
        T? result = default;
        Exception? failure = null;
        var thread = new Thread(() =>
        {
            try
            {
                ScriptThread.MarkCurrent();
                result = action();
            }
            catch (Exception exception)
            {
                failure = exception;
            }
        });
        thread.Start();
        thread.Join();
        if (failure != null)
            System.Runtime.ExceptionServices.ExceptionDispatchInfo.Capture(failure).Throw();
        return result!;
    }
}
