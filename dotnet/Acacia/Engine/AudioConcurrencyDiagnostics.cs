namespace Acacia.Engine;

internal readonly record struct AudioConcurrencyDiagnostics(ulong Rejected, ulong Stolen, ulong DroppedNotices);
