using System.Text.Json.Serialization;
using Acacia.Engine.Audio;

namespace Acacia.Engine;

[JsonSerializable(typeof(AudioDiagnostics))]
[JsonSerializable(typeof(AudioSampleMemory))]
[JsonSerializable(typeof(AudioBankInspection))]
[JsonSerializable(typeof(AudioVcaInspection))]
[JsonSerializable(typeof(AudioRenderState))]
[JsonSerializable(typeof(AudioListenerSelection))]
[JsonSerializable(typeof(AudioGraphPin))]
[JsonSerializable(typeof(AudioBusCpuCost))]
[JsonSerializable(typeof(AudioEffectKind))]
[JsonSerializable(typeof(AudioEffectLoadState))]
[JsonSerializable(typeof(AudioCpuCost))]
[JsonSerializable(typeof(EventState))]
[JsonSerializable(typeof(AudioBuiltinParameterInspection))]
[JsonSerializable(typeof(AudioTempoSegmentInspection))]
[JsonSerializable(typeof(AudioInputPermission))]
[JsonSerializable(typeof(AudioInputSessionInspection))]
[JsonSerializable(typeof(AudioProcessorKind))]
internal partial class AudioInspectionJsonContext : JsonSerializerContext { }
