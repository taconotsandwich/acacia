# acacia-animation2d-import

The import worker's typed-data importer for sprite animation: it bakes an
authored `.acaciadata` sprite clip into the `StoredSpriteAnimationClip`
that `acacia-animation2d` loads.

Package: `acacia-animation2d`. Zone: tooling.

## Responsibilities

- Owns the `acacia.animation2d.spriteanimationclip` importer: parse,
  validate, declare the frame sprites as references, encode, write.
- Holds no clip format or timing rules of its own: the stored type comes
  from `acacia-animation2d`, the direction and playback helpers from
  `acacia-animation-core`, and the encoding from `encode_stored` in
  `acacia-import-support`.

## Layout

| Module | Responsibility |
|---|---|
| `sprite_animation_clip` | `SpriteAnimationClipDocument` (schema `acacia.sprite_animation_clip`), the importer and its `PlaybackDirection` variant table |

## Key types

- `SpriteAnimationClipDocument`: type, schema, optional name,
  `repeat_count`, `direction` and frames of sprite and duration.

## Invariants and decisions

1. The document is strict: unknown keys, another type or schema, no
   frames, or a duration that is not finite and positive is an error
   that names its field (`frames[i].duration`).
2. `references` names each frame's sprite by its field
   (`frames[i].sprite`), so a sprite that is no asset fails on that frame.
3. A clip is refused when `playback_cycle_duration` finds no valid period
   for its direction, or a finite `repeat_count` makes
   `playback_repeat_duration` infinite: the same helpers that time the
   animator's playback.
4. Every declared sprite is a dependency of the output.

## Dependencies

- `acacia-animation-core`, `acacia-animation2d` (`asset-data`),
  `acacia-import-core`, `acacia-import-support` (`sprite`), `acacia-asset`,
  `acacia-core`.
- Dependent: `acacia-import`, behind its `acacia-animation2d` feature.

## Testing

- `src/tests/sprite_animation_clip/mod.rs`: the direction table, field
  rules, schema identity and the named bad sprite, with
  `acacia-import-test-support` and `tempfile` projects.
- Steps: `breadth.acacia-animation2d-import`.

## Entry points

- `register`, which `crates/acacia-import/src/worker/builtins/packages.rs`
  calls when the `acacia-animation2d` package is enabled.
