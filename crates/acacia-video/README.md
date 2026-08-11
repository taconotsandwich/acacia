# Acacia Video

`acacia-video` uses FFmpeg as its only container, video, and audio backend.
Imported assets keep their original compressed container bytes. At runtime each
loaded clip owns one shared temporary source file, decodes audio once, and opens
one streaming video decoder per presented UI surface.

## System Dependencies

FFmpeg development libraries and `pkg-config` must be available when the video
package is built. Matching FFmpeg shared libraries must also be installed on the
machine running the editor or player. The package currently supports native
desktop builds only; Acacia rejects cross-compiled, Web, Android, and iOS player
builds that enable `acacia-video`.

Ubuntu/Debian packages:

```sh
sudo apt-get install pkg-config libavcodec-dev libavformat-dev libavutil-dev \
  libswresample-dev libswscale-dev
```

macOS with Homebrew:

```sh
brew install ffmpeg pkg-config
```

Container and codec support follows the installed FFmpeg build. Acacia does not
ship a fallback decoder or support the former `AVID` baked format.

Runtime `<Video src="...">` values resolve through the asset catalog first;
uncataloged filesystem paths are supported for external and development media.
Import validation decodes the complete source before preserving its compressed
bytes. Runtime PCM is capped at 512 MiB per clip until streamed audio lands.

Acacia does not redistribute FFmpeg. Applications are responsible for the
license terms and notices of the system FFmpeg build they link and distribute;
distribution-sensitive projects should select an LGPL-compatible FFmpeg build
rather than assuming a package-manager build excludes GPL components.
