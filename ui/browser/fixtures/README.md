# Voice playback fixture

`voice.ogg` is an original, generated two-second mono Opus silence fixture, not
recorded speech or third-party audio. It uses a single Ogg stream (serial 1), an
OpusHead with 48 kHz input and 312 samples of pre-skip, an OpusTags vendor of
`Palomar test silence`, and 100 silence packets (`f8 ff fe`). The final granule
position is 96000. Ogg page checksums use polynomial `0x04c11db7`.

Regenerate from the repository root with
`python3 ui/browser/fixtures/generate-voice.py` (standard library only).

The browser playback tests must decode this fixture and trigger an actual
`playing` event. Rust upload fixtures elsewhere intentionally contain only
signature prefixes and cannot establish browser decoding support.
