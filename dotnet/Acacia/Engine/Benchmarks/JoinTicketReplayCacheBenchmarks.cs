using Acacia.Engine.Networking;
using BenchmarkDotNet.Attributes;

namespace Acacia.Engine.Benchmarks;

[MemoryDiagnoser]
public class JoinTicketReplayCacheBenchmarks
{
    private const int Capacity = JoinTicketWire.MaxReplayCapacity;
    private JoinTicketReplayCache _cache = null!;
    private ulong _nonceScope;

    [GlobalSetup]
    public void Setup()
    {
        BenchmarkFixture sample = BenchmarkSamples.Require("sample-core");
        _nonceScope = sample.WorkloadSeed("sample-core");
        _cache = new JoinTicketReplayCache(Capacity);
    }

    [IterationSetup(Target = nameof(Fill))]
    public void SetupFill()
    {
        _cache.Clear();
        if (!_cache.TrySpend(new JoinTicketNonce(_nonceScope, 1), expiresAt: 100, oldestAcceptedExpiration: 0))
        {
            throw new InvalidOperationException("Replay cache fill setup failed.");
        }
    }

    [IterationSetup(Target = nameof(Replacement))]
    public void SetupReplacement()
    {
        _cache.Clear();
        for (int index = 0; index < Capacity; index++)
        {
            if (
                !_cache.TrySpend(
                    new JoinTicketNonce(_nonceScope, checked((ulong)index + 1)),
                    expiresAt: 100,
                    oldestAcceptedExpiration: 0
                )
            )
            {
                throw new InvalidOperationException("Replay cache replacement setup failed.");
            }
        }
    }

    [Benchmark(Description = "network.replay-cache.fill", OperationsPerInvoke = Capacity - 1)]
    public bool Fill()
    {
        bool accepted = true;
        for (int index = 1; index < Capacity; index++)
        {
            accepted &= _cache.TrySpend(
                new JoinTicketNonce(_nonceScope, checked((ulong)index + 1)),
                expiresAt: 100,
                oldestAcceptedExpiration: 0
            );
        }
        return accepted;
    }

    [Benchmark(Description = "network.replay-cache.replacement", OperationsPerInvoke = Capacity)]
    public bool Replacement()
    {
        bool accepted = true;
        for (int index = 0; index < Capacity; index++)
        {
            accepted &= _cache.TrySpend(
                new JoinTicketNonce(unchecked(_nonceScope + 1), checked((ulong)index + 1)),
                expiresAt: 300,
                oldestAcceptedExpiration: 101
            );
        }
        return accepted;
    }
}
