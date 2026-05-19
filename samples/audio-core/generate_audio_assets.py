from __future__ import annotations

import math
import wave
from pathlib import Path

SAMPLE_RATE = 48_000
OUTPUT_DIR = Path(__file__).resolve().parent / "assets" / "audio"


def clamp_sample(value: float) -> int:
    value = max(-1.0, min(1.0, value))
    return int(value * 32767.0)


def write_wav(name: str, channels: int, seconds: float, sample_at) -> None:
    frames = int(SAMPLE_RATE * seconds)
    OUTPUT_DIR.mkdir(parents=True, exist_ok=True)
    path = OUTPUT_DIR / name
    with wave.open(str(path), "wb") as out:
        out.setnchannels(channels)
        out.setsampwidth(2)
        out.setframerate(SAMPLE_RATE)
        for frame in range(frames):
            t = frame / SAMPLE_RATE
            samples = sample_at(t)
            if channels == 1:
                samples = (samples,)
            frame_bytes = b"".join(
                clamp_sample(sample).to_bytes(2, "little", signed=True)
                for sample in samples
            )
            out.writeframesraw(frame_bytes)


def music_loop_sample(t: float) -> tuple[float, float]:
    fade = min(t / 0.04, (1.0 - t) / 0.04, 1.0)
    fade = max(0.0, fade)
    root = math.sin(2.0 * math.pi * 220.0 * t)
    fifth = math.sin(2.0 * math.pi * 330.0 * t)
    shimmer = math.sin(2.0 * math.pi * 880.0 * t)
    left = (0.23 * root + 0.10 * fifth + 0.04 * shimmer) * fade
    right = (0.18 * root + 0.14 * fifth - 0.03 * shimmer) * fade
    return left, right


def impact_sample(t: float) -> float:
    envelope = math.exp(-26.0 * t)
    body = math.sin(2.0 * math.pi * 120.0 * t)
    click = math.sin(2.0 * math.pi * 1800.0 * t)
    return (0.85 * body + 0.22 * click) * envelope


def ui_confirm_sample(t: float) -> float:
    frequency = 880.0 if t < 0.07 else 1320.0
    envelope = min(t / 0.01, (0.16 - t) / 0.025, 1.0)
    envelope = max(0.0, envelope)
    return 0.42 * math.sin(2.0 * math.pi * frequency * t) * envelope


def main() -> None:
    write_wav("music_loop.wav", 2, 1.0, music_loop_sample)
    write_wav("impact.wav", 1, 0.22, impact_sample)
    write_wav("ui_confirm.wav", 1, 0.16, ui_confirm_sample)


if __name__ == "__main__":
    main()
