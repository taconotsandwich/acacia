using System.Diagnostics;
using System.Text.Json;
using Acacia.Engine.Tests;

try
{
    var cases = new Dictionary<string, Func<Task<long>>>
    {
        ["network.managed-websocket.browser-stop"] = async () =>
        {
            long elapsed = 0;
            await ManagedWebSocketCloseWorkload.StopAsync(action =>
            {
                long started = Stopwatch.GetTimestamp();
                action();
                elapsed = Stopwatch.GetElapsedTime(started).Ticks * 100;
            });
            return elapsed;
        },
        ["network.managed-websocket.disconnect"] = async () =>
        {
            long elapsed = 0;
            await ManagedWebSocketCloseWorkload.DisconnectAsync(async action =>
            {
                long started = Stopwatch.GetTimestamp();
                await action();
                elapsed = Stopwatch.GetElapsedTime(started).Ticks * 100;
            });
            return elapsed;
        },
    };
    IEnumerable<KeyValuePair<string, Func<Task<long>>>> selected = cases;
    if (args is ["--case", string caseId] && cases.TryGetValue(caseId, out var selectedWork))
        selected = [new(caseId, selectedWork)];
    else if (args.Length != 0)
        throw new ArgumentException("usage: Acacia.Engine.LatencyBenchmarks [--case <id>]");

    string output = Environment.GetEnvironmentVariable("ACACIA_BENCH_OUTPUT")
        ?? throw new InvalidOperationException("Run through just bench run.");
    foreach (var (id, work) in selected)
    {
        long elapsed = await work();
        File.AppendAllText(
            output,
            JsonSerializer.Serialize(
                new
                {
                    @case = id,
                    metric = "nanoseconds",
                    value = elapsed,
                }
            ) + "\n"
        );
    }
    return 0;
}
catch (Exception error)
{
    Console.Error.WriteLine(error);
    return 1;
}
