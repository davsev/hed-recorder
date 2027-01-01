# Hed

_Hed (הד) is Hebrew for "echo"._

**Free meeting notes and dictation that run on your own computer.**

Hed notices when a call starts in Google Meet, Slack, Zoom or Teams and offers to record it, or
you press **New meeting** yourself. It records your microphone and the call's audio,
transcribes both live on your computer, and when the call ends writes clean notes: a summary,
key points, decisions, action items and open questions. Between meetings, hold a shortcut in any
app, speak, and let go: your words are typed where the cursor is.

No account, no subscription. Your recordings stay on your computer, and a copy of the transcripts
goes to your own Google Drive only if you connect it. Speech-to-text is [whisper.cpp](https://github.com/ggml-org/whisper.cpp);
the notes come from an AI that is built into Hed and runs on your computer, or from
[Ollama](https://ollama.com) or any OpenAI-compatible server you choose.

![AI notes for a meeting, with action items you can tick](docs/images/notes.png)

## Your meetings stay yours

Hed is an open-source take on apps like Granola and Wispr Flow, for people who like how those
work but want to keep the data themselves. Hed has no server and no account:

- Recordings, transcripts and notes are plain files in a folder on your computer.
- Speech becomes text on your computer. The audio is never sent anywhere.
- AI notes, questions and dictation tidy-up use the AI built into Hed, on your computer. If you
  pick a hosted provider such as Groq or OpenAI in Settings, the text they work on (your
  transcript and notes, with the words in your dictionary) is sent to that provider. Automatic summaries use Hed's built-in AI
  by default. For any other server (even localhost), turn on **Also with** that
  server in Settings > Summary explicitly. Upgrading or changing the server never
  grants that permission; manual summaries remain available.
- If you connect Google Drive, a copy of the notes and transcripts goes to your own Drive.
- Otherwise Hed goes online only to download the speech and AI models you choose.

## What it does

- **Notices your calls.** When a meeting app or a browser starts using the microphone, a small
  window asks whether to record. The recording stops by itself when the call ends. Settings >
  Recording can also make it record by itself, or turn this off. Under **Always record** you list
  the ones to record without asking, by title or by a participant's name, email or company
  domain. It works by looking at which
  app has the microphone open, on your computer; Hed never joins the call, so tell people
  you're recording.
- **Always there.** Hed opens in the background when you sign in, and closing its window leaves
  it in the menu bar (Windows: near the clock). Its icon there opens it, starts or stops a
  recording, and quits. Settings > General turns either off. On Linux closing the window
  quits, so minimise it instead. Quit Hed before you replace it with a newer version.
- **Works without a call too.** **New meeting** records what your microphone hears, for a
  conversation in the room.
- **Meeting notes.** Type a few words while you listen. Afterwards, **Write notes with AI**
  combines your notes with the transcript. Your points always stay in; the transcript fills
  in the detail. Edit the result, tick off action items, copy it all as Markdown.
- **Who said what.** Your microphone is "Me", the call's audio is "Them". When the mic also
  picks up the speakers, the duplicate is dropped.
- **Live transcript** a few seconds behind the conversation, in 99 languages, detected
  automatically.
- **Calls in Hebrew and English.** Choose "Hebrew or English (detects each call)" in Settings: each
  call is detected as one or the other. Turn on **More accurate Hebrew** for much better
  Hebrew from [ivrit.ai](https://huggingface.co/ivrit-ai/whisper-large-v3-turbo-ggml); English
  calls keep the regular model. Hebrew shows right to left in notes and transcripts.
- **Your names and terms.** Teach Hed the names, products and jargon it gets wrong, in Settings >
  Dictionary: one at a time, or a whole [list](#teach-hed-your-words). It works for transcripts,
  summaries and dictation, in Hebrew too.
- **Fix what was heard wrong.** In **Transcript**, type what was written and what was said, and Hed
  fixes it in the whole transcript and the summary, and from then on in every meeting. Or edit
  one line. During a call, a note such as "they said Hed, not head" puts the summary right.
- **A small window during calls.** It opens over your other apps when a call starts and closes when
  the call ends: see that both sides are heard, open your notes, stop. Drag it by the dots, or
  close it with the ✕ while the recording goes on.
- **In English and Hebrew.** The whole app, laid out right to left in Hebrew. It starts in your
  computer's language; Settings switches it.
- **Ask** questions about any past meeting ("What did we decide about pricing?").
- **Dictation anywhere.** Hold `Ctrl+Shift+Space` (macOS: `Control+Option+Space`), speak,
  let go, and the text is pasted. Tap once for hands-free and tap again to finish. Turn on
  *Tidy dictated text with AI* to drop the "um"s and fix punctuation.
- **Your files.** Every meeting is a folder in `Documents/Hed` with `notes.md`,
  `meeting.json`. Pick another folder in Settings.
- **No recordings kept.** The audio (`mic.wav`, `system.wav`) is deleted once the whole transcript
  is saved. It stays only while a transcript is unfinished or empty, so the meeting isn't lost:
  Hed finishes it the next time it opens, or press **Transcribe again**. Meetings recorded before
  Hed did this keep their audio until you delete it in Settings.
- **Recurring meetings.** Give a meeting a series, such as *Weekly sync*, and all of them are kept
  in one folder. A later meeting with the same title joins it by itself. Choose the series in the
  sidebar to see only those meetings.
- **Export data.** Save a series, or everything, as spreadsheets (CSV): one row per meeting, and
  one row per thing said.
- **Google Drive, if you want it.** Connect your own account and Hed keeps the notes and
  transcripts there as Google Docs, never the audio. There is no server in between.
  [How it works](docs/google-drive.md).

| During a call | Transcript |
| --- | --- |
| ![Notes over a call, with the small bar under them](docs/images/recording.png) | ![Transcript with Me and Them](docs/images/transcript.png) |

## Download

Free, no account needed. All versions are on the [releases page](../../releases).

| System | File |
| --- | --- |
| Mac with Apple silicon (M1 or later) | [hed-macos-arm64.dmg](../../releases/latest/download/hed-macos-arm64.dmg) |
| Mac with Intel | [hed-macos-x64.dmg](../../releases/latest/download/hed-macos-x64.dmg) |
| Windows 10 or 11 | [hed-windows-x64.zip](../../releases/latest/download/hed-windows-x64.zip) |
| Linux (x64, Ubuntu 22.04 or newer) | [hed-linux-x64.tar.gz](../../releases/latest/download/hed-linux-x64.tar.gz) |

Hed is not signed with a paid Apple or Microsoft certificate, so your system warns you the
first time you open it.

**Mac**

1. Open the `.dmg` and drag Hed to Applications.
2. Open Hed. macOS says *"Hed" Not Opened*. Press **Done**, not *Move to Trash*. The
   message closes and Hed stays closed: that is expected, step 3 opens it.
3. Go to **System Settings > Privacy & Security**, scroll down to the message about Hed, and
   press **Open Anyway**. Confirm with your password, and Hed opens. You only do this once per
   download.

**Windows:** unzip and open `hed.exe`. If SmartScreen appears, press **More info > Run anyway**.

**Linux:** `tar -xzf hed-linux-x64.tar.gz && ./hed`

On Windows and Linux keep `llama-server`, the built-in AI, in the same folder as Hed.

To check a download, compare it with `SHA256SUMS.txt` on the releases page.

## Get started

1. [Download Hed](#download) and open it, or [build it yourself](#build-it-yourself).
2. Settings opens first: press **Download small** to get the speech model (466 MB,
   once). `base` is faster on older computers; `large-v3-turbo` is the most accurate.
3. After your first meeting, open **Summary** and press **Download and write the summary**. Hed
   downloads its AI once (4.6 GB, or 2.8 GB on computers with less than 12 GB of memory) and
   writes the summary when it's done. Nothing else to install. From then on every meeting is
   summarised by itself when it ends using the built-in AI; Settings > Summary can turn that off.
4. Join a call and press **Record** when Hed asks, or press **New meeting** any time.

### The AI that writes the notes

The built-in AI is Google's [Gemma 4](https://huggingface.co/ggml-org/gemma-4-E4B-it-GGUF)
(Apache-2.0), run by [llama.cpp](https://github.com/ggml-org/llama.cpp). It needs macOS 13.3 or
newer, or Windows 10, or Linux. Macs with Apple silicon use the graphics chip. Elsewhere the
processor does the work, so a long meeting can take many minutes. It gives its memory back
after five minutes without work.

Prefer another one? Settings > Summary also has Ollama and LM Studio, which run on your computer,
and Groq and OpenAI, which get your transcript and notes and need an API key.

### Teach Hed your words

Settings > Dictionary > **Choose a file** takes a CSV or text file, and you can also drop the file on
that page. Each line is a term, or a mistake and its correction:

```
Kubernetes
נועה ברקוביץ'
whisper flow,Wispr Flow
קוברנטיס,Kubernetes
```

Any AI chat can write one: ask it for a CSV of your team's names, products and terms, one on each
line. A correction always applies, to whole words, and in Hebrew also after ו, ה, ב, ל, מ, ש and
כ. A term alone is a hint to the speech model and to the AI, which helps often but not always. About the newest
50 terms fit in that hint; the AI that writes the summary gets a few hundred. The **More accurate
Hebrew** model takes no hints, so for Hebrew calls add corrections.

### Which calls Hed notices

Zoom, Teams, Slack huddles, Webex, Discord, FaceTime, WhatsApp, Telegram, Signal, GoTo and
RingCentral as apps, and calls in Chrome, Safari, Edge, Firefox, Brave, Arc, Dia, Opera, Vivaldi and
Chromium. `hed detect` prints what it sees.

| System | Needs | Knows the meeting's name |
| --- | --- | --- |
| macOS | 14.2 or newer | Google Meet, Teams and Slack, once Hed is allowed in Privacy & Security > Accessibility (Hed asks on its first page); others from the Calendar app |
| Windows | Nothing | Google Meet, Teams and Slack |
| Linux | `pactl` (PulseAudio or PipeWire) | No; calls in a browser show the browser's name |

Participants are known on macOS only, from the Calendar app. Turn on **Know who is in a call from
Calendar** in Settings > Recording, and add your Google or other account under System
Settings > Internet Accounts. Hed reads it on your Mac when a call starts. It takes the
participants from an event only when the call clearly belongs to it: the same Meet link or title,
or the only event now with a link to that meeting app. A call that isn't in the calendar is
matched by its title alone.

### Recording the other people on the call

| System | What to do |
| --- | --- |
| Windows | Nothing: Hed records what the computer plays. |
| macOS 14.6+ | Allow **System Audio Recording** when asked. |
| Older macOS | Install a loopback driver such as BlackHole, and pick it in Settings > Recording. |
| Linux | Pick the **Monitor of …** input of your speakers in Settings > Recording. |

**Test the sound** in Settings > Recording shows whether both sides are heard, without recording.
Headphones give the cleanest transcript. On macOS, dictation needs Hed allowed in
Privacy & Security > Accessibility so it can paste. On Linux, the global shortcut needs X11.

## Build it yourself

Needs [Rust](https://rustup.rs) 1.92+, CMake and a C++ compiler. On Debian or Ubuntu also:

```sh
sudo apt-get install cmake clang libasound2-dev libxkbcommon-dev libwayland-dev libx11-dev \
  libxrandr-dev libxi-dev libgl1-mesa-dev libxdo-dev libxtst-dev
```

```sh
packaging/llama-server.sh            # once: the built-in AI, into target/release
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
hed quit                                # close the Hed that is running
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
mic ─┐                      ┌─ mic.wav / system.wav (until transcribed)
     ├─ 16 kHz mono ─ pause-aware chunks (6–25 s) ─ whisper.cpp ─ transcript (Me / Them)
call ┘                                                               │
                                     your notes + transcript ─ LLM ─ AI notes
```

`src/audio.rs` captures and resamples, `src/session.rs` writes the WAVs and cuts the audio at
pauses, `src/transcribe.rs` runs Whisper on one background thread (dictation goes first),
`src/dictionary.rs` corrects names and terms,
`src/drive.rs` copies transcripts to Google Drive, `src/llm.rs` asks the AI for notes, `src/local_ai.rs`
downloads and runs the built-in one, `src/calls/` notices online meetings, `src/background/` keeps Hed running, `src/dictation.rs` handles the
shortcut and pasting. `src/app.rs` holds the app's state and `src/app/` draws it: the main window,
the settings and the small bar, with the colours and controls in `src/ui.rs`. Interface texts are
written in both languages side by side, `t("New meeting", "פגישה חדשה")` (`src/lang.rs`).

## Contributing

Bug reports, ideas and pull requests are welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. The bundled IBM Plex fonts are
under the SIL Open Font License (`assets/fonts/OFL.txt`).
