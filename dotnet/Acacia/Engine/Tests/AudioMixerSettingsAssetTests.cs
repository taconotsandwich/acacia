using Acacia.Engine.Audio;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AudioMixerSettingsAssetTests : IDisposable
{
    private static readonly AssetId Id = AssetId.FromStableName("settings://audio_mixer");

    public AudioMixerSettingsAssetTests() => DataBridge.ClearCache();

    public void Dispose() => DataBridge.ClearCache();

    [Fact]
    public void EndingGameplaySessionReleasesCachedEngineSettings()
    {
        Load("type = \"acacia.audio.audiomixersettings\"\nbuffer_size = 128\noutput_mode = \"manual\"");
        Assert.Equal(128, ProjectSettings.Get<AudioMixerSettingsAsset>().BufferSize);
        GameplayAssemblyLoader.Shutdown();
        Assert.Null(DataBridge.GetCached(Id));
        Assert.Equal(512, ProjectSettings.Get<AudioMixerSettingsAsset>().BufferSize);
        Assert.Equal(AudioOutputMode.Realtime, ProjectSettings.Get<AudioMixerSettingsAsset>().OutputMode);
    }

    [Fact]
    public void RetiredBusesLoadWithTheSettings()
    {
        Load(
            """
            type = "acacia.audio.audiomixersettings"

            [[retired_buses]]
            id = 2
            name = "Ambience"
            replacement = "SFX"
            """
        );

        AudioRetiredBusConfig retired = Assert.Single(ProjectSettings.Get<AudioMixerSettingsAsset>().RetiredBuses);
        Assert.Equal(2u, retired.Id);
        Assert.Equal("Ambience", retired.Name);
        Assert.Equal("SFX", retired.Replacement);
    }

    [Fact]
    public void BinarySettingsLoadAuthoredFormatsBackendsAndVoiceLimits()
    {
        Load(
            """
            type = "acacia.audio.audiomixersettings"
            sample_rate = 44100
            buffer_size = 256
            physical_voices = 2
            virtual_voices = 8
            stream_ring_ms = 750
            stream_decode_frames = 2048
            stream_read_chunk_bytes = 512
            stream_refill_percent = 73
            stream_prebuffer_percent = 51
            max_stream_voices = 4
            spatializer = "hrtf"
            output_device = "coreaudio:headphones"
            output_backend = "coreaudio"
            output_fallback_backend = "phase"
            output_mode = "manual"
            [mix_layout]
            kind = "speakers"
            speakers = ["front_right", "front_left"]
            """
        );
        var settings = ProjectSettings.Get<AudioMixerSettingsAsset>();
        Assert.Equal(Id, settings.Id);
        Assert.Equal(44100, settings.SampleRate);
        Assert.Equal(256, settings.BufferSize);
        Assert.Equal(2, settings.PhysicalVoices);
        Assert.Equal(8, settings.VirtualVoices);
        Assert.Equal(750, settings.StreamRingMs);
        Assert.Equal(2048, settings.StreamDecodeFrames);
        Assert.Equal(512, settings.StreamReadChunkBytes);
        Assert.Equal(73, settings.StreamRefillPercent);
        Assert.Equal(51, settings.StreamPrebufferPercent);
        Assert.Equal(4, settings.MaxStreamVoices);
        Assert.Equal("coreaudio:headphones", settings.OutputDevice);
        Assert.Equal(AudioBackend.CoreAudio, settings.OutputBackend);
        Assert.Equal(AudioBackend.Phase, settings.OutputFallbackBackend);
        Assert.Equal(AudioOutputMode.Manual, settings.OutputMode);
        Assert.Equal(new[] { AudioSpeaker.FrontRight, AudioSpeaker.FrontLeft }, settings.MixLayout!.Speakers.ToArray());
    }

    [Fact]
    public void FailedReloadKeepsTheCachedSettingsAndTheFailedValue()
    {
        Load(
            """
            type = "acacia.audio.audiomixersettings"
            output_backend = "alsa"
            """
        );
        var settings = ProjectSettings.Get<AudioMixerSettingsAsset>();
        var error = Assert.Throws<TreeValueException>(() =>
            DataBridge.ReloadCachedDataAsset(
                Id,
                TestDataPayload.Encode(
                    """
                    type = "acacia.audio.audiomixersettings"
                    output_backend = "missing"
                    """
                )
            )
        );
        Assert.Equal("output_backend", error.Path);
        Assert.Same(settings, ProjectSettings.Get<AudioMixerSettingsAsset>());
        Assert.Equal(AudioBackend.Alsa, settings.OutputBackend);
    }

    [Theory]
    [InlineData("[mix_layout]\nkind = \"discrete\"\nchannels = 0", "mix_layout")]
    [InlineData("[mix_layout]\nkind = \"discrete\"\nchannels = 65", "mix_layout")]
    [InlineData("[mix_layout]\nkind = \"speakers\"\nspeakers = [\"front_left\", \"front_left\"]", "mix_layout")]
    [InlineData("[mix_layout]\nkind = \"speakers\"\nspeakers = [\"nonexistent\"]", "mix_layout")]
    [InlineData("output_mode = \"unknown\"", "output_mode")]
    public void InvalidAuthoredValuesDoNotEnterTheCache(string fields, string path)
    {
        byte[] payload = TestDataPayload.Encode("type = \"acacia.audio.audiomixersettings\"\n" + fields);
        Assert.Equal(path, Assert.Throws<TreeValueException>(() => DataBridge.CacheDataAsset(Id, payload)).Path);
        Assert.Null(DataBridge.GetCached(Id));
    }

    private static void Load(string text) =>
        Assert.Equal(0, DataBridge.CacheDataAsset(Id, TestDataPayload.Encode(text)));

    [Fact]
    public void MixerGraphRetainsRoutingSidechainsAndExistingEffectPresets()
    {
        Load(
            """
            type = "acacia.audio.audiomixersettings"
            [master]
            volume_db = -3.0
            [[master.effects]]
            type = "Gain"
            gain_db = -6.0
            [[buses]]
            name = "Music"
            id = 7
            parent = "Master"
            vca = "Backing"
            volume_db = -2.0
            [buses.sidechain]
            key_bus = "Vocal"
            ratio = 2.0
            [[buses.effects]]
            type = "Reverb"
            decay_seconds = 3.5
            [[buses.effects]]
            type = "ConvolutionReverb"
            ir = "project://assets/hall.wav"
            mix = 0.25
            [[buses]]
            name = "Vocal"
            [[sends]]
            source = "Vocal"
            target = "Music"
            level = 0.5
            tap = "PreFader"
            [[sends]]
            source = "Music"
            target = "Master"
            level = 0.25
            [[vcas]]
            name = "Backing"
            volume_db = -1.5
            """
        );
        var settings = ProjectSettings.Get<AudioMixerSettingsAsset>();
        Assert.Equal(-3f, settings.Master.VolumeDb);
        var gain = Assert.Single(settings.Master.Effects);
        Assert.Equal(AudioEffectKind.Gain, gain.Kind);
        Assert.Equal(new AudioEffectParameter((int)AudioGainParam.GainDb, -6f), Assert.Single(gain.Parameters!));
        var music = settings.Buses[0];
        Assert.Equal("Music", music.Name);
        Assert.Equal(7u, music.Id);
        Assert.Equal("Master", music.Parent);
        Assert.Equal("Backing", music.Vca);
        Assert.Equal(-2f, music.VolumeDb);
        Assert.Equal("Vocal", music.Sidechain!.KeyBus);
        Assert.Equal(2f, music.Sidechain.Ratio);
        Assert.Equal(-24f, music.Sidechain.ThresholdDb);
        Assert.Equal(0.01f, music.Sidechain.AttackSeconds);
        Assert.Equal(0.1f, music.Sidechain.ReleaseSeconds);
        Assert.Equal(
            new AudioEffectParameter((int)AudioReverbParam.DecaySeconds, 3.5f),
            Assert.Single(music.Effects[0].Parameters!)
        );
        Assert.Equal("project://assets/hall.wav", music.Effects[1].ImpulseResponse);
        Assert.Equal(
            new AudioEffectParameter((int)AudioConvolutionReverbParam.Mix, 0.25f),
            Assert.Single(music.Effects[1].Parameters!)
        );
        Assert.Null(settings.Buses[1].Id);
        Assert.Null(settings.Buses[1].Parent);
        Assert.Null(settings.Buses[1].Sidechain);
        Assert.Empty(settings.Buses[1].Effects);
        Assert.Equal(AudioSendTap.PreFader, settings.Sends[0].Tap);
        Assert.Equal("Vocal", settings.Sends[0].Source);
        Assert.Equal("Music", settings.Sends[0].Target);
        Assert.Equal(0.5f, settings.Sends[0].Level);
        Assert.Equal(AudioSendTap.PostFader, settings.Sends[1].Tap);
        Assert.Equal("Backing", Assert.Single(settings.Vcas).Name);
        Assert.Equal(-1.5f, settings.Vcas[0].VolumeDb);
    }

    [Fact]
    public void ExplicitEmptyBusGraphAndBlankDeviceMatchNativeDefaults()
    {
        Load(
            """
            type = "acacia.audio.audiomixersettings"
            buses = []
            output_device = "   "
            """
        );
        var settings = ProjectSettings.Get<AudioMixerSettingsAsset>();
        Assert.Empty(settings.Buses);
        Assert.Null(settings.OutputDevice);
    }

    [Fact]
    public void MultibandConfigurationMapsBandsToTheRuntimeParameters()
    {
        Load(
            """
            type = "acacia.audio.audiomixersettings"
            [[master.effects]]
            type = "MultibandDynamics"
            low_crossover_hz = 200.0
            high_crossover_hz = 2500.0
            lookahead_ms = 5.0
            sidechain = 0
            [[master.effects.bands]]
            upper_threshold_db = -12.0
            [[master.effects.bands]]
            lower_ratio = 0.5
            [[master.effects.bands]]
            gain_db = -4.0
            """
        );
        var effect = Assert.Single(ProjectSettings.Get<AudioMixerSettingsAsset>().Master.Effects);
        Assert.Equal(AudioEffectKind.MultibandDynamics, effect.Kind);
        Assert.Equal(AudioBusId.Master, effect.Sidechain);
        Assert.Equal(
            new[]
            {
                new AudioEffectParameter((int)AudioMultibandDynamicsParam.LowCrossoverHz, 200f),
                new AudioEffectParameter((int)AudioMultibandDynamicsParam.HighCrossoverHz, 2500f),
                new AudioEffectParameter((int)AudioMultibandDynamicsParam.LowUpperThresholdDb, -12f),
                new AudioEffectParameter((int)AudioMultibandDynamicsParam.MidLowerRatio, 0.5f),
                new AudioEffectParameter((int)AudioMultibandDynamicsParam.HighGainDb, -4f),
                new AudioEffectParameter((int)AudioMultibandDynamicsParam.LookaheadMs, 5f),
            },
            effect.Parameters
        );
    }

    [Fact]
    public void MultibandConfigurationMapsTheTopBandToTheRuntimeParameters()
    {
        Load(
            """
            type = "acacia.audio.audiomixersettings"
            [[master.effects]]
            type = "MultibandDynamics"
            top_crossover_hz = 7000.0
            [master.effects.top_band]
            upper_threshold_db = -18.0
            upper_ratio = 3.0
            lower_threshold_db = -50.0
            lower_ratio = 0.5
            attack_ms = 2.0
            release_ms = 40.0
            gain_db = 1.5
            """
        );
        var effect = Assert.Single(ProjectSettings.Get<AudioMixerSettingsAsset>().Master.Effects);
        Assert.Equal(
            new[]
            {
                new AudioEffectParameter((int)AudioMultibandDynamicsParam.TopCrossoverHz, 7000f),
                new AudioEffectParameter((int)AudioMultibandDynamicsParam.TopUpperThresholdDb, -18f),
                new AudioEffectParameter((int)AudioMultibandDynamicsParam.TopUpperRatio, 3f),
                new AudioEffectParameter((int)AudioMultibandDynamicsParam.TopLowerThresholdDb, -50f),
                new AudioEffectParameter((int)AudioMultibandDynamicsParam.TopLowerRatio, 0.5f),
                new AudioEffectParameter((int)AudioMultibandDynamicsParam.TopAttackMs, 2f),
                new AudioEffectParameter((int)AudioMultibandDynamicsParam.TopReleaseMs, 40f),
                new AudioEffectParameter((int)AudioMultibandDynamicsParam.TopGainDb, 1.5f),
                new AudioEffectParameter((int)AudioMultibandDynamicsParam.TopMix, 1f),
            },
            effect.Parameters
        );
    }

    [Fact]
    public void AnEmptyTopBandStillTurnsTheBandOn()
    {
        Load(
            """
            type = "acacia.audio.audiomixersettings"
            [[master.effects]]
            type = "MultibandDynamics"
            [master.effects.top_band]
            """
        );
        var effect = Assert.Single(ProjectSettings.Get<AudioMixerSettingsAsset>().Master.Effects);
        Assert.Equal(
            new[] { new AudioEffectParameter((int)AudioMultibandDynamicsParam.TopMix, 1f) },
            effect.Parameters
        );
    }

    [Fact]
    public void MultibandConfigurationWithoutATopBandLeavesItUnset()
    {
        Load(
            """
            type = "acacia.audio.audiomixersettings"
            [[master.effects]]
            type = "MultibandDynamics"
            low_crossover_hz = 200.0
            """
        );
        var effect = Assert.Single(ProjectSettings.Get<AudioMixerSettingsAsset>().Master.Effects);
        Assert.Equal(
            new[] { new AudioEffectParameter((int)AudioMultibandDynamicsParam.LowCrossoverHz, 200f) },
            effect.Parameters
        );
    }

    [Fact]
    public void HarmonizerConfigurationMapsItsVoicesToTheRuntimeParameters()
    {
        Load(
            """
            type = "acacia.audio.audiomixersettings"
            [[master.effects]]
            type = "Harmonizer"
            voice_1_semitones = 7.0
            voice_1_level = 0.75
            voice_2_semitones = -5.0
            voice_2_level = 0.25
            mix = 0.5
            """
        );
        var effect = Assert.Single(ProjectSettings.Get<AudioMixerSettingsAsset>().Master.Effects);
        Assert.Equal(AudioEffectKind.Harmonizer, effect.Kind);
        Assert.Equal(
            new[]
            {
                new AudioEffectParameter((int)AudioHarmonizerParam.Voice1Semitones, 7f),
                new AudioEffectParameter((int)AudioHarmonizerParam.Voice1Level, 0.75f),
                new AudioEffectParameter((int)AudioHarmonizerParam.Voice2Semitones, -5f),
                new AudioEffectParameter((int)AudioHarmonizerParam.Voice2Level, 0.25f),
                new AudioEffectParameter((int)AudioHarmonizerParam.Mix, 0.5f),
            },
            effect.Parameters
        );
    }

    [Fact]
    public void EqConfigurationMapsTheSubAndAirBandsToTheRuntimeParameters()
    {
        Load(
            """
            type = "acacia.audio.audiomixersettings"
            [[master.effects]]
            type = "Eq"
            sub_frequency = 45.0
            sub_q = 1.2
            sub_gain_db = 3.0
            air_frequency = 15000.0
            air_q = 0.8
            air_gain_db = -2.0
            """
        );
        var effect = Assert.Single(ProjectSettings.Get<AudioMixerSettingsAsset>().Master.Effects);
        Assert.Equal(
            new[]
            {
                new AudioEffectParameter((int)AudioEqParam.SubFrequency, 45f),
                new AudioEffectParameter((int)AudioEqParam.SubQ, 1.2f),
                new AudioEffectParameter((int)AudioEqParam.SubGainDb, 3f),
                new AudioEffectParameter((int)AudioEqParam.AirFrequency, 15000f),
                new AudioEffectParameter((int)AudioEqParam.AirQ, 0.8f),
                new AudioEffectParameter((int)AudioEqParam.AirGainDb, -2f),
            },
            effect.Parameters
        );
    }

    [Theory]
    [InlineData("type = \"ConvolutionReverb\"")]
    [InlineData("type = \"Custom\"")]
    [InlineData("type = \"Gain\"\ngain_db = \"loud\"")]
    [InlineData("type = \"Gain\"\ngain_db = 1.0e40")]
    [InlineData("type = \"Gain\"\nsidechain = 0")]
    [InlineData("type = \"MultibandDynamics\"\nsidechain = -1")]
    [InlineData("type = \"MultibandDynamics\"\nsidechain = 4294967296")]
    [InlineData("type = \"MultibandDynamics\"\nsidechain = 0.5")]
    [InlineData("type = \"MultibandDynamics\"\n[[master.effects.bands]]\ngain_db = 0.0")]
    [InlineData("type = \"MultibandDynamics\"\ntop_crossover_hz = \"high\"")]
    [InlineData("type = \"MultibandDynamics\"\ntop_band = 3")]
    [InlineData("type = \"MultibandDynamics\"\n[master.effects.top_band]\ngain_db = \"loud\"")]
    [InlineData("type = \"Harmonizer\"\nvoice_1_level = \"loud\"")]
    [InlineData("type = \"Harmonizer\"\nvoice_2_semitones = 1.0e40")]
    public void InvalidEffectReloadPreservesTheOriginalGraph(string effectFields)
    {
        Load(
            """
            type = "acacia.audio.audiomixersettings"
            [master]
            volume_db = -4.0
            """
        );
        var settings = ProjectSettings.Get<AudioMixerSettingsAsset>();
        var master = settings.Master;
        byte[] payload = TestDataPayload.Encode(
            "type = \"acacia.audio.audiomixersettings\"\n[[master.effects]]\n" + effectFields
        );
        Assert.Throws<TreeValueException>(() => DataBridge.ReloadCachedDataAsset(Id, payload));
        Assert.Same(master, settings.Master);
        Assert.Equal(-4f, settings.Master.VolumeDb);
    }

    [Fact]
    public void SavedMixerSettingsWithEffectsLoadsAndSavesUnchanged()
    {
        Load(
            """
            type = "acacia.audio.audiomixersettings"
            [master]
            volume_db = -3.0
            [[master.effects]]
            type = "Gain"
            gain_db = -6.0
            [[master.effects]]
            type = "MultibandDynamics"
            low_crossover_hz = 200.0
            high_crossover_hz = 2500.0
            lookahead_ms = 5.0
            sidechain = 1
            top_crossover_hz = 7000.0
            [[master.effects.bands]]
            upper_threshold_db = -12.0
            [[master.effects.bands]]
            lower_ratio = 0.5
            [[master.effects.bands]]
            gain_db = -4.0
            [master.effects.top_band]
            gain_db = 1.5
            [[buses]]
            name = "Music"
            id = 1
            volume_db = -2.0
            [[buses.effects]]
            type = "Reverb"
            decay_seconds = 3.5
            [[buses.effects]]
            type = "ConvolutionReverb"
            ir = "project://assets/hall.wav"
            mix = 0.25
            """
        );
        var loaded = ProjectSettings.Get<AudioMixerSettingsAsset>();
        byte[] saved = TreeSerializer.Write(loaded);
        var reloaded = TreeSerializer.Read<AudioMixerSettingsAsset>(saved, TreeLoadMode.Strict);

        Assert.Equal(loaded.Master.VolumeDb, reloaded.Master.VolumeDb);
        Assert.Equal(2, reloaded.Master.Effects.Length);
        Assert.Equal(AudioEffectKind.Gain, reloaded.Master.Effects[0].Kind);
        Assert.Equal(loaded.Master.Effects[0].Parameters, reloaded.Master.Effects[0].Parameters);
        Assert.Equal(AudioEffectKind.MultibandDynamics, reloaded.Master.Effects[1].Kind);
        Assert.Equal(AudioBusId.Music, reloaded.Master.Effects[1].Sidechain);
        Assert.Equal(loaded.Master.Effects[1].Parameters, reloaded.Master.Effects[1].Parameters);
        var music = Assert.Single(reloaded.Buses);
        Assert.Equal("Music", music.Name);
        Assert.Equal(2, music.Effects.Length);
        Assert.Equal(AudioEffectKind.Reverb, music.Effects[0].Kind);
        Assert.Equal(loaded.Buses[0].Effects[0].Parameters, music.Effects[0].Parameters);
        Assert.Equal(AudioEffectKind.ConvolutionReverb, music.Effects[1].Kind);
        Assert.Equal("project://assets/hall.wav", music.Effects[1].ImpulseResponse);
        Assert.Equal(loaded.Buses[0].Effects[1].Parameters, music.Effects[1].Parameters);
    }
}
