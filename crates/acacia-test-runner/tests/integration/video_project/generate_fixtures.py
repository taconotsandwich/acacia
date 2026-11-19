"""Run with uv run --no-project; requires FFmpeg with libsvtav1 and libopus."""

from pathlib import Path
import subprocess


for name, channels in [("stereo", 2), ("mono", 1)]:
    frames = bytearray()
    for frame in range(8):
        top_left = (255, 0, 0) if frame < 4 else (0, 255, 0)
        if name == "mono":
            top_left = (0, 0, 255)
        colors = [top_left, (255, 255, 255), (0, 0, 0),
                  (255, 255, 0) if name == "stereo" else (255, 0, 255)]
        for y in range(64):
            for x in range(64):
                frames.extend(colors[(y // 32) * 2 + x // 32])
    subprocess.run([
        "ffmpeg", "-hide_banner", "-loglevel", "error", "-y",
        "-f", "rawvideo", "-pixel_format", "rgb24", "-video_size", "64x64",
        "-framerate", "8", "-i", "pipe:0", "-f", "lavfi", "-i",
        "sine=frequency=440:sample_rate=48000:duration=1",
        "-vf", "scale=out_color_matrix=bt709:out_range=limited,format=yuv420p",
        "-c:v", "libsvtav1", "-preset", "12", "-crf", "1", "-g", "8",
        "-colorspace", "bt709", "-color_primaries", "bt709",
        "-color_trc", "iec61966-2-1", "-color_range", "tv",
        "-c:a", "libopus", "-ac", str(channels), "-shortest",
        str(Path(__file__).with_name(f"{name}.webm")),
    ], input=frames, check=True)
