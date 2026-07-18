using BenchmarkDotNet.Running;

BenchmarkSwitcher.FromAssembly(typeof(FfiBoundaryBenchmarks).Assembly).Run(args);
