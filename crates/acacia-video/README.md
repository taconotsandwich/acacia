# Acacia Video

`acacia-video` plays one media profile: **AV1 video with Opus audio**. It links
nothing copyleft and needs no system libraries -- the decoder is `re_rav1d`, a
Rust port of dav1d (BSD-2-Clause), with `ropus` for Opus (BSD-3-Clause) and
Symphonia for the container (MPL-2.0). All three build with plain cargo, so
there is nothing to install before building the video package.

That is a licensing and patent decision, not a taste in codecs. AV1 and Opus are
royalty-free, so Acacia can ship the decoder itself and a game made with Acacia
inherits no codec licensing obligation and no patent exposure. `just copyleft`
walks the player's dependency closure and fails if a copyleft crate -- or a
permissive crate that links a copyleft native library -- ever appears in it.

Imported assets keep their original compressed container bytes. A clip reads its
container as a byte range, so it decodes straight out of a packed asset archive
with no path and no copy; audio is decoded once and shared, and each presented
UI surface opens its own streaming video decoder.

Decoded frames leave the decoder as planar YUV 4:2:0 and are uploaded as three
`R8Unorm` planes. The YUV-to-RGB conversion and the transfer function happen in
the fragment shader, so no full-frame colour conversion runs on the CPU.

## Backends

Decoding goes through a registry that probes each compiled-in backend against
the device and takes the first that accepts. The software AV1 decoder is the
terminal fallback: it always ships and every other backend degrades to it, which
is what makes AV1 playable on machines with no AV1 hardware at all -- Apple
exposes no AV1 decoder below M3, and PC AV1 decode starts at 2020 silicon.

Hardware backends default to off until their conformance suite has run on that
class of device. `ACACIA_VIDEO_BACKEND` forces one, which is how a conformance
run pins the decoder; forcing removes the fallback on purpose, so a run that
would have quietly completed on the software decoder fails instead.
`VideoSnapshot` reports which backend was chosen and why the others declined.

## Media the engine cannot play

Anything outside the canonical profile is refused by name rather than half
decoded. Reading arbitrary author media -- probing it, validating it, pulling a
poster frame out of it -- is `acacia-video-ffmpeg`'s job. That crate links
FFmpeg, only the editor and the importer depend on it, and nothing a game ships
reaches it.

The package currently supports native desktop builds only; Acacia rejects
cross-compiled, Web, Android, and iOS player builds that enable `acacia-video`.

## Runtime notes

`<Video src="...">` values resolve through the asset catalog first. A value the
catalog does not know is read off the filesystem only when an approved root
contains it, and **nothing is approved by default** -- a shipped player reads no
file until its project says which directories it may read. The editor and play
mode approve the open project's directory, which is what keeps the affordance
where it was meant to be: pointing a `<Video>` at media the project has not
imported yet.

A game opts in by authoring `settings/project/video_filesystem.toml`:

```toml
roots = ["media", "/opt/shared-footage"]
```

A relative root resolves against the process working directory, the same rule a
relative `src` follows. There is deliberately no environment variable and no
scripting call that widens this: both would let something outside the package
decide what the process may read. `acacia_video::filesystem` states the whole
policy.

Import validation decodes the complete source before preserving its compressed
bytes. Runtime playback decodes audio into a fixed 120 ms mixer ring with at
most one 120 ms Opus packet held by its worker.
