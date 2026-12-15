namespace Acacia.Engine.Benchmarks;

internal sealed class BenchmarkFixture
{
    private readonly IReadOnlyDictionary<string, ulong> _seeds;

    internal BenchmarkFixture(IReadOnlyDictionary<string, ulong> seeds) => _seeds = seeds;

    internal ulong WorkloadSeed(string id) =>
        _seeds.TryGetValue(id, out ulong seed)
            ? seed
            : throw new InvalidOperationException($"Sample '{id}' was not required during benchmark setup.");

    internal string WorkloadTag(string id) => $"sample-{WorkloadSeed(id):x16}";
}
