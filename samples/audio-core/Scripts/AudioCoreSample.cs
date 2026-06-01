using System;
using System.Numerics;
using Acacia.Engine;

namespace Acacia.Samples.AudioCore;

[RequireComponent(typeof(AudioListener3D))]
public sealed partial class AudioCoreSample : AcaciaScript, IStart, IUpdate, IOnDestroy
{
    public AssetRef<AudioClipAsset> MusicLoop;
    public AssetRef<AudioClipAsset> Impact;
    public AssetRef<AudioClipAsset> UiConfirm;

    private AssetHandle<AudioClipAsset>? _musicHandle;
    private AssetHandle<AudioClipAsset>? _impactHandle;
    private AssetHandle<AudioClipAsset>? _uiHandle;
    private AudioSource3D? _musicSource;
    private float _orbitSeconds;

    public void Start()
    {
        _musicHandle = Assets.Load(MusicLoop);
        _impactHandle = Assets.Load(Impact);
        _uiHandle = Assets.Load(UiConfirm);

        ProjectAudioBuses.MusicBus.Volume = 0.8f;
        ProjectAudioBuses.SfxBus.Volume = 1.0f;
        ProjectAudioBuses.UiBus.Volume = 0.9f;
    }

    public void Update()
    {
        TryStartMusic();
        OrbitMusicSource();

        if (Keyboard.Current.StartedThisFrame(Key.Space))
            PlayImpact();

        if (Keyboard.Current.StartedThisFrame(Key.Enter))
            PlayUiConfirm();
    }

    public void OnDestroy()
    {
        _musicSource?.StopAll(0.2f);
        _musicHandle?.Dispose();
        _impactHandle?.Dispose();
        _uiHandle?.Dispose();
    }

    private void TryStartMusic()
    {
        if (_musicSource != null || _musicHandle is not { IsLoaded: true } music)
            return;

        _musicSource = Audio.SpawnAt3D(
            music.Asset,
            new Vector3(0f, 1.5f, 0f),
            new AudioSpawnOptions
            {
                Playback = new AudioPlayOptions
                {
                    Bus = ProjectAudioBuses.Music,
                    Loop = true,
                    Volume = 0.75f,
                    FadeIn = AudioFade.Linear(0.35f),
                    Attenuation = new AudioAttenuation
                    {
                        MinDistance = 4f,
                        MaxDistance = 28f,
                        Mode = AudioAttenuationMode.InverseSquared,
                    },
                },
            });
    }

    private void OrbitMusicSource()
    {
        if (_musicSource == null)
            return;

        _orbitSeconds += Time.DeltaTime;
        float x = MathF.Cos(_orbitSeconds * 0.35f) * 2.5f;
        float z = MathF.Sin(_orbitSeconds * 0.35f) * 2.5f;
        _musicSource.Transform3D.WorldPosition = new Vector3(x, 1.5f, z);
    }

    private void PlayImpact()
    {
        if (_impactHandle is not { IsLoaded: true } impact)
            return;

        Audio.PlayAt3D(
            impact.Asset,
            new Vector3(0f, 0.75f, 3f),
            new AudioPlayOptions
            {
                Bus = ProjectAudioBuses.Sfx,
                Volume = 1.0f,
                Pitch = 0.96f + Random.Shared.NextSingle() * 0.08f,
                Attenuation = AudioAttenuation.Default,
            });
    }

    private void PlayUiConfirm()
    {
        if (_uiHandle is not { IsLoaded: true } ui)
            return;

        Audio.Play(
            ui.Asset,
            new AudioPlayOptions
            {
                Bus = ProjectAudioBuses.Ui,
                Volume = 0.65f,
                FadeIn = AudioFade.Immediate,
            });
    }
}
