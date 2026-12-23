# SV1 duration fallback for SV2/R3 voices (experimental)

This is a modified RynthVX 1.1.0 working tree. It lets SV2/R3 voicebanks that
ship without a local duration model (for example Kasane Teto AI 2 rev 200/201/205)
borrow the original SV1/Flat duration model from `models/duration/sv1_duration.dnni`
instead of requiring the optional `duration_predictor.wasm`.

Only the **duration timing** comes from the SV1 model. The v205 f0 / timbre /
vocoder stages still see the real v205 phonemes, so voice identity and language
accent are unchanged. Phones absent from the SV1 phone tables (new v205 languages
and numbered breaths) are mapped to the closest Japanese SV1 proxy by source
class for duration prediction only; this is approximate.

## Modified files

- `src/synthesis/voice/duration.rs`
  - independent-timing Sv2 voices try `sv1_duration.dnni` before the wasm provider;
  - per-record phone frames are re-fit to the Sv2 F0 note-frame totals (fixes
    `F0 corrected phone frames do not cover their notes`, e.g. at 194 BPM);
  - missing v205 phonemes/languages are class-mapped to SV1 Japanese proxies;
  - `used_silence_fallback` flags on borrowed-duration predictions are cleared
    so the Sv2 acoustic stage does not reject v205's new phonemes.
- `src/synthesis/duration_models.rs` — look for `sv1_duration.dnni` beside the
  executable (`.\`, `.\models\duration\`, `.\std-resources\duration\`) and count
  it in `available()`.
- `src/synthesis/voice/inventory/shared_duration/library.rs` — ignore the v2
  `sv1_duration.dnni` in the v3 shared-duration candidate scan.
- `src/synthesis/stages/f0/frontend/gap_parts.rs` — clamp a stale `gap_suffix`.
- `src/synthesis/stages/f0/partition.rs` — do not coda/post-rest-split notes
  carrying gap prefix/suffix.
- `src/synthesis/engine/articulation.rs` — clamp `gap_suffix` after short-rest
  restoration rewrites phone lists (fixes `Cached gap suffix exceeds source
  phones`).
- `src/synthesis/score/lyrics/korean.rs` — look up bare `w`+vowel Korean
  syllables (`와` → `wa`, `위` → `wi`, etc.) that SynthV 2's Korean dictionary
  lacks by reusing the matching `g`-onset entry without its `g` phone. Without
  this, RynthVX turns the whole contiguous Korean note block into a `sil`
  error (red `!`), e.g. for `여 명 이 발 가 와`.
- `src/synthesis/score/options.rs` — accept SynthV 2's per-note
  `phonesetOverride` attribute (RynthVX's own edits use `phoneset`). Treating
  it as unsupported made every such note show a stale-looking `!` even though
  its phonemes rendered correctly (the attribute was stripped and recorded as
  a note error).

## Runtime model location

`%LOCALAPPDATA%\RynthV\models\duration\sv1_duration.dnni` (user copy) or beside
the exe: `models\duration\sv1_duration.dnni`.

The model used by the local installer is Teto SV1 rev 104's own duration model
`7b0ea690ada94b4484b50d9d64a21cae.dnni` (DNNI v2, 2.13M params), renamed to
`sv1_duration.dnni`. Model weights are not committed to this repository.

## Build (Windows, Rust 1.99.0 + MSVC Build Tools)

```powershell
$env:RUSTUP_TOOLCHAIN = '1.99.0'
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '10'
$env:CARGO_PROFILE_RELEASE_LTO = 'off'
cargo build --release --locked --bin rynthvx --bin rynthvx-synth
```

Original project: https://github.com/ItsPoofy/rynthvx (MIT License).
