# acacia-download

Fetches digest-pinned tool archives and extracts their regular files
under a caller-owned staging directory.

Package: none. Zone: tooling.

## Responsibilities

- Bounds network setup, idle body reads, total time and archive sizes.
- Verifies the compressed bytes while streaming and confines extraction
  to relative paths. The caller owns cache identity, locking and publication.

## Layout

| Module | Responsibility |
|---|---|
| `download` | HTTP policy, streaming digest verification and temporary archive ownership |
| `download_transport` | Cancellation and per-read idle timeout over ureq's transport |
| `archive` | Confined tar.gz and zip extraction with an expanded byte cap |

## Key types

- `DownloadRequest` selects the URL, digest and HTTPS redirect limit.
- `DownloadControl` carries the caller's cancellation flag and deadline.
- `DownloadedArchive` removes the verified temporary file when dropped.
- `DownloadError` and `ArchiveError` describe transport, digest and
  extraction failures without knowing the installed tool.

## Invariants and decisions

1. The compressed archive is capped at 1 GiB and expanded files at 4 GiB.
2. The digest covers the identity-encoded response body before extraction.
3. Extraction requires a fresh directory, refuses traversal and links,
   and creates each output file exclusively.

## Dependencies

- `acacia-process-supervisor` supplies deadline and cancellation checks.
- `ureq`, `sha2`, `flate2`, `tar` and `zip` supply HTTP, hashing and decoding.
- `acacia-scripting-build` uses SHA-512 and disallows redirects.
  `acacia-test-runner` uses SHA-256 and allows HTTPS release redirects.

## Testing

- `src/tests/` uses local archive fixtures and loopback HTTP servers.
- Step `breadth.acacia-download`.

## Entry points

- `download::fetch` and `archive::extract`.
