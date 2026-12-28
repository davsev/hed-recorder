# Hed

_Hed (הד) is Hebrew for "echo"._

**Free meeting notes and dictation that run on your own computer.**

Hed notices when a call starts in Google Meet, Slack, Zoom or Teams and offers to record it, or
you press **New meeting** yourself. It records your microphone and the call's audio,
transcribes both live on your computer, and when the call ends writes clean notes: a summary,
key points, decisions, action items and open questions. Between meetings, hold a shortcut in any
app, speak, and let go: your words are typed where the cursor is.

No account, no subscription, no upload. Speech-to-text is [whisper.cpp](https://github.com/ggml-org/whisper.cpp);
the notes come from a local model through [Ollama](https://ollama.com) by default, or from any
OpenAI-compatible server you choose.

![AI notes for a meeting, with action items you can tick](docs/images/notes.png)

## What it does

- **Notices your calls.** When a meeting app or a browser starts using the microphone, a small
  window asks whether to record, and asks again to stop when the call ends. Settings > Online
  meetings can also make it record by itself, or turn this off. It works by looking at which
  app has the microphone open, on your computer; Hed never joins the call, so tell people
  you're recording.
- **Works without a call too.** **New meeting** records what your microphone hears, for a
  conversation in the room.
- **Meeting notes.** Type a few words while you listen. Afterwards, **Write notes with AI**
  combines your notes with the transcript. Your points always stay in; the transcript fills
  in the detail. Edit the result, tick off action items, copy it all as Markdown.
- **Who said what.** Your microphone is "Me", the call's audio is "Them". When the mic also
  picks up the speakers, the duplicate is dropped.
- **Live transcript** a few seconds behind the conversation, in 99 languages, detected
  automatically.
- **Ask** questions about any past meeting ("What did we decide about pricing?").
- **Dictation anywhere.** Hold `Ctrl+Shift+Space` (macOS: `Control+Option+Space`), speak,
  let go, and the text is pasted. Tap once for hands-free and tap again to finish. Turn on
  *Tidy dictated text with AI* to drop the "um"s and fix punctuation.
- **Your files.** Every meeting is a folder in `Documents/Hed` with `notes.md`,
  `meeting.json` and the audio (`mic.wav`, `system.wav`). **Transcribe again** reruns the
  audio with a better model whenever you like.

| Live recording | Transcript |
| --- | --- |
| ![Recording with level meters](docs/images/recording.png) | ![Transcript with Me and Them](docs/images/transcript.png) |

## Get started

1. Download Hed for your system from the
   [latest build](../../actions/workflows/build.yml) (or a release), or build it yourself (below).
2. Open it. Settings opens first: press **Download small** to get the speech model (466 MB,
   once). `base` is faster on older computers; `large-v3-turbo` is the most accurate.
3. For AI notes, install [Ollama](https://ollama.com) and run `ollama pull llama3.2`. Bigger
   models write better notes if your computer can run them (`ollama pull qwen2.5:14b`, then
   put that name in Settings > AI notes). Prefer a hosted model? Pick Groq or OpenAI in Settings and
   paste an API key.
4. Join a call and press **Record** when Hed asks, or press **New meeting** any time.

### Which calls Hed notices

Zoom, Teams, Slack huddles, Webex, Discord, FaceTime, WhatsApp, Telegram, Signal, GoTo and
RingCentral as apps, and calls in Chrome, Safari, Edge, Firefox, Brave, Arc, Dia, Opera, Vivaldi and
Chromium. Hed has to be open. `hed detect` prints what it sees.

| System | Needs | Knows the meeting's name |
| --- | --- | --- |
| macOS | 14.2 or newer | Google Meet, Teams and Slack, once Hed is allowed in Privacy & Security > Accessibility |
| Windows | Nothing | Google Meet, Teams and Slack |
| Linux | `pactl` (PulseAudio or PipeWire) | No; calls in a browser show the browser's name |

### Recording the other people on the call

| System | What to do |
| --- | --- |
| Windows | Nothing: Hed records what the computer plays. |
| macOS 14.6+ | Allow **System Audio Recording** when asked. |
| Older macOS | Install a loopback driver such as BlackHole, and pick it in Settings > Computer audio. |
| Linux | Pick the **Monitor of …** input of your speakers in Settings > Computer audio. |

Headphones give the cleanest transcript. On macOS, dictation needs Hed allowed in
Privacy & Security > Accessibility so it can paste. On Linux, the global shortcut needs X11.

## Build it yourself

Needs [Rust](https://rustup.rs) 1.88+, CMake and a C++ compiler. On Debian or Ubuntu also:

```sh
sudo apt-get install cmake clang libasound2-dev libxkbcommon-dev libwayland-dev libx11-dev \
  libxrandr-dev libxi-dev libgl1-mesa-dev libxdo-dev libxtst-dev
```

```sh
cargo run --release                  # the app
cargo build --release --features cuda    # NVIDIA GPU transcription (or --features vulkan)
packaging/macos/bundle.sh            # macOS: wrap it as Hed.app
```

Apple Silicon Macs use the GPU (Metal) automatically.

### Command line

```sh
hed transcribe call.wav --language es   # print a transcript of any WAV file
hed notes ~/Documents/Hed/2026-12-17_10-00-00   # write AI notes for a meeting
hed list                                # saved meetings
hed detect                              # who is using the microphone now, and any call
```

## Keep building it with Craft Anything

Hed is a plain Rust + egui project, the same stack as
[Craft Anything](https://github.com/storytold/craft-anything), so its builder can keep
changing it in place:

```sh
craft-anything-cli rebuild - "Add a calendar view of meetings" --project-folder ./hed --existing edit
```

## How it works

```
mic ─┐                      ┌─ mic.wav / system.wav
     ├─ 16 kHz mono ─ pause-aware chunks (6–25 s) ─ whisper.cpp ─ transcript (Me / Them)
call ┘                                                               │
                                     your notes + transcript ─ LLM ─ AI notes
```

`src/audio.rs` captures and resamples, `src/session.rs` writes the WAVs and cuts the audio at
pauses, `src/transcribe.rs` runs Whisper on one background thread (dictation goes first),
`src/llm.rs` talks to Ollama's API or any `/chat/completions` server, `src/calls/` notices online meetings,
`src/dictation.rs` handles the shortcut and pasting, and `src/app.rs` is the window.

## Licence

MIT or Apache-2.0, at your option.
