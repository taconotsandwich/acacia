namespace Acacia.Engine;

public readonly record struct AudioConcurrencyDiagnostics(ulong Rejected, ulong Stolen, ulong DroppedNotices);
