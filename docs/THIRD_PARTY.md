# Third-party materials

Kernmantle source is Apache-2.0. The local package is an unsigned integration
build. Review native transitive notices, model attribution and the exact
Debian dependencies again before public binary distribution.

- [sherpa-onnx 1.13.4](https://github.com/k2-fsa/sherpa-onnx/releases/tag/v1.13.4)
  supplies the Rust interface and Linux static **no-tts** C API (Apache-2.0).
  The CPU runtime is ONNX Runtime 1.27.0 (MIT). Its licensing and third-party
  notices are in `licenses/onnxruntime.txt`.
- Native speech components include Kaldi, kaldi-decoder, kaldi-native-fbank,
  OpenFst, kaldifst and SentencePiece (Apache-2.0). See the top-level license
  and `licenses/kaldifst.txt`. KISS FFT is BSD-3-Clause, Mark Borgerding,
  see `licenses/kissfft.txt`. The package puts these files in its doc directory.
- [Streaming English Zipformer](https://github.com/k2-fsa/sherpa-onnx/releases/tag/asr-models)
  uses the 2023-06-26 export of [Zengwei's LibriSpeech model](https://huggingface.co/Zengwei/icefall-asr-librispeech-streaming-zipformer-2023-05-17).
  Its archive README declares Apache-2.0 and is retained beside the model.
  The SHA-256 pins on that release asset reflect the downloaded content.
  They detect future changes and do not establish an independent signature.
  `assets/bpe.vocab` is a text conversion of that archive's `bpe.model`, one
  SentencePiece `id_to_piece(i)` and `get_score(i)` pair per line in ID order.
- Synthetic demonstration clips were generated locally with FFmpeg's Flite
  filter using Carnegie Mellon University's SLT and RMS voices. No user
  audio is included. To regenerate the preview clips, substitute the matching
  phrase and name, for example
  `ffmpeg -f lavfi -i "flite=text='computer volume up':voice=slt" -ar 16000 demo-volume.wav`.
  The other SLT phrases are “computer open calculator” and “stop listening”.
  The private-server test uses “computer mute” with the RMS voice and
  `-af 'aresample=16000,adelay=240,apad=pad_dur=0.6'`.
- Cargo.lock pins Rust dependencies. The packaging script collects available
  runtime crate license texts into `rust-licenses.txt`. PulseAudio utilities,
  playerctl, eSpeak NG and desktop apps run as separate system programs and
  are not bundled.
