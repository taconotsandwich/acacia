using Acacia.Engine.Window;

namespace Acacia.Engine;

internal readonly record struct AudioCpuCost(ulong AvgMicros, ulong MaxMicros, ulong Window, ulong Measurements);
