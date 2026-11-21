use std::{path::Path, process::Command};
fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [action, _, destination] if action == "prepare" => {
            assert!(std::env::var_os("ACACIA_BENCH_RUN").is_none());
            std::fs::create_dir_all(destination).unwrap();
            let status = Command::new("ffmpeg")
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=1920x1080:rate=30:duration=1",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:sample_rate=48000:duration=1",
                    "-c:v",
                    "libsvtav1",
                    "-preset",
                    "12",
                    "-crf",
                    "40",
                    "-svtav1-params",
                    "lp=4",
                    "-pix_fmt",
                    "yuv420p",
                    "-c:a",
                    "libopus",
                    "-ac",
                    "2",
                    "-shortest",
                ])
                .arg(Path::new(destination).join("release.webm"))
                .status()
                .unwrap();
            assert!(status.success(), "prepare full-HD video/audio fixture");
        }
        [action, _] if action == "run" => acacia_video::workloads::combined::release_workload(),
        _ => panic!("expected prepare ROOT DEST or run DEST"),
    }
}
