namespace Acacia.Engine;

/// <summary>
/// Bus processing cost; inclusive cost adds upstream voices, buses and sidechains, counting each shared dependency
/// once.
/// </summary>
internal readonly record struct AudioBusCpuCost(AudioCpuCost Exclusive, AudioCpuCost Inclusive);
