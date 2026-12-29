# Kitabolo

[![A reader asks for an adventure story and gets a suggestion, opens Treasure Island, taps a word for its meaning and hears the page in Hindi and Tamil. Then a crooked Hindi scan becomes a clean English book, a book arrives from the web, and the pages take other looks and colours](docs/demo.webp)](https://kitabolo.taila2fe1e.ts.net/demo/english.mp4)

**A personal voice librarian, in English and 10 Indian languages.** Tell Kitabolo your mood and she suggests a book that fits, and says why. She brings it from the web or opens your own, turns each page into your language, reads it to you and talks about it with you.

[**Try Kitabolo**](https://kitabolo.taila2fe1e.ts.net/) (no login) · [**Watch the demo with sound**](https://kitabolo.taila2fe1e.ts.net/demo/) (4:43, in Hindi and Gujarati with English subtitles; waiting times are cut) · [**Demo in English**](https://kitabolo.taila2fe1e.ts.net/demo/english.mp4) (3:44, starts with one live session without cuts; the reader’s lines were recorded beforehand; also [on GitHub](https://github.com/ket3n/kitabolo/releases/tag/demo-4)) · [**See all she can do**](https://kitabolo.taila2fe1e.ts.net/#features)

**Powered by [Sarvam AI](https://www.sarvam.ai).** Built for the **Read More Books** track of the [Sarvam Year-End Hackathon](https://www.sarvam.ai/year-end-hackathon).

## Why Kitabolo

People want to read more, but they stop at small hurdles. They don’t know what to pick. The book is only in English, or only a crooked scan. A hard word or a forgotten character breaks the flow, and the book is never opened again. Each hurdle usually means another app or another search.

A good librarian would help with all of it, so that is what Kitabolo is: one voice that stays with you from “what should I read?” to the last page.

## What makes her different

- **She recommends like a person.** Say “I have twenty minutes and I want to laugh.” She asks back when she needs to, says why a book fits you, and remembers what you like in your browser, where you can see it and remove it.
- **The book arrives in your language.** A page is translated when you open it, so a book fetched a minute ago can be read or heard in Hindi, Tamil or Odia, with every word marked as she speaks.
- **Indian stories in their own words.** Premchand’s *ईदगाह*, Tagore’s *কাবুলিওয়ালা*, Fakir Mohan Senapati’s *ରେବତୀ* and Gurajada Apparao’s *దిద్దుబాటు* are one tap away on the first screen. Read or hear them in the original or in your language, or ask her to look for others on Wikisource.
- **Your own books become beautiful.** Give her an EPUB, a PDF, a text file or a photo of a page, even a crooked scan in Hindi. It opens as a clean, designed page that you can translate, hear and ask about.
- **Books are dressed for their story.** A sea adventure, a ghost story and a fairy tale each get their own paper, letters and ornaments. Small sketches open chapters and scenes, and the original illustrations appear where they may be used.
- **She knows how far you have read.** Ask why someone did that, or tap a name to remember who it is. She answers from the pages up to yours, and a second check looks out for spoilers and invented details.
- **There are no commands to learn.** Hold the button and use your own words: turn the page, read slower, go back to English, undo that.
- **She writes your notes.** Say a thought aloud and find it written neatly beside the line.

## Try a reading session

Open the [live app](https://kitabolo.taila2fe1e.ts.net/) without an API key. Tap the librarian in the middle (**Hold to talk**), read what the microphone hears and turn it on. Then hold the button while you talk and let go to send. **Always listen** is for hands-free use, and you can choose **Type** instead of talking. Four Indian stories and seven classics stand ready on the first screen, and **What I can do** shows everything with examples.

| Try saying | What happens |
| --- | --- |
| “Hi.” | She greets you and says what she can do for you. |
| “Find me something really funny to read.” | She suggests books and says why they fit, or asks what you are in the mood for. |
| “मुझे प्रेमचंद की ईदगाह सुनाओ” | She opens Premchand’s story from Wikisource and starts reading it to you. |
| “Open the first one.” | The book opens on its own paper. If it is not on her shelves, she fetches it first. |
| “Read it to me in Hindi.” or “मराठीत वाचून दाखव.” | The page changes to that language and she reads it aloud. |
| “What does this word mean?” | She pauses and explains. You can also tap a word on the page. |
| “Who is Silver?” while reading *Treasure Island* | A short reminder from the pages up to yours. Tapping the name does the same. |
| “Note that the captain is hiding from someone.” | The tidied note gets a mark beside that place. |
| “Go on.” | She picks up where she stopped. Later, **My shelf** in the same browser opens the book at your page. |

These are starting points, so ask in your own words. **Conversation** shows what Kitabolo heard, how she responded and which actions you can undo. The hosted app has a daily credit limit. If it is reached, the [recorded demo](https://github.com/ket3n/kitabolo/releases/tag/demo-4) is still available.

## More about reading

- **Books from the web.** Ask by title, author, subject or anything you remember of the story. If a book is not on her shelves, she looks for a free edition on Project Gutenberg. Say “open Indian Home Rule and read it”, and she fetches it if needed, opens it and starts reading. For books with no known free copy, she shows where to buy them. She finds articles too.
- **Your own files.** Add an unlocked EPUB, PDF, text file, JPEG or PNG up to 30 MiB. Scanned PDFs can have up to 1,000 pages. Pages are processed as you go, so only processed pages are searchable.
- **Two ways to read.** Turn pages, bookmark a passage and underline text in **Read myself**. In **Read to me**, change the speed, repeat a passage or ask about the open page. On the pages before the story, choose **Start story** or say “skip the index” when Kitabolo knows where the story begins.
- **Looks.** There are looks for adventure and sea stories, horror, fairy tales, romance, detective stories, science fiction and books about India. Page colours include white, pale yellow, old paper, green and night, from the menu or by asking.
- **Notes.** Tap a mark to read, change or remove its note, or say “show my notes” to list the ones in the open book.
- **Your place.** The browser remembers reading positions, recent searches and preferences.

### Languages

Hindi, Marathi, Tamil, Bengali, Telugu, Kannada, Gujarati, Punjabi, Malayalam, Odia and English. You can choose a language in the menu or ask for it. A longer sentence in another language can switch the conversation. An open book keeps its reading language until you ask to change it.

## How Kitabolo uses Sarvam

Seven Sarvam products work together behind one voice.

The browser sends the reader’s words together with the current screen and recent conversation. The Rust server uses that context to distinguish “the second one” on a results page from “a little slower” during narration. It can answer directly, ask a question, search the collection or return a sequence of reading controls.

| Reading task | Sarvam integration |
| --- | --- |
| Hear the reader | **Saaras** (`saaras:v4`) transcribes speech. **Prism** (`sarvam-prism`) helps identify the request and distinguish it from nearby conversation. It also checks that suggested books suit the request, that a tapped word is a character’s name, and that an answer does not run ahead of the reader or add details the pages do not have. For chapter openings and scenes along the way, it picks small drawings from a fixed set, and for a book outside the catalogue it picks the look of its pages. |
| Write down a note | **Dictate** (`POST /v2/dictate`) turns the recording into a clean note in the language spoken, without the “um”s or the request itself. If it cannot, the words the action planner understood are kept. |
| Hold a conversation | **Sarvam-105B** (`sarvam-105b`) plans actions, suggests books, introduces results, answers questions, says who a character is and translates text. `gemma4`, also from Token Factory, is a fallback for selected requests. |
| Search books by meaning, across languages | **Token Factory** serves **EmbeddingGemma 2** (`embeddinggemma-2`), which finds passages by meaning alongside a local full-text index in Rust. **Prism** then compares the likely pages. |
| Read a scan | **Document AI** (`sarvam-vision-v1`) extracts text from page images and scanned PDFs. |
| Read aloud | **Bulbul** (`bulbul:v4-flash`) produces narration and spoken replies. The browser follows the words during playback. |

Explore the [conversation logic](src/talk.rs), [action planner](src/agent.rs), [book finder](src/finder.rs), [Sarvam client](src/sarvam.rs) and [browser API](docs/api.md).

## Setup

Use Linux with Git, [Rust 1.91 or newer and Cargo](https://rustup.rs), an internet connection and a [Sarvam API key](https://docs.sarvam.ai/api/getting-started/quickstart). The server includes the HTML, CSS and JavaScript in [web/](web/). There is no separate frontend build.

### 1. Build the starter library

```bash
git clone https://github.com/ket3n/kitabolo.git
cd kitabolo
cargo run --release -- setup
```

Setup downloads the Project Gutenberg catalogue and starter texts into `data/`, then builds a local index. The collection depends on which editions pass the catalogue checks and download successfully. The hosted library is larger.

### 2. Start the server

In Bash, enter the key at the hidden prompt. Keep it on the server.

```bash
read -rsp 'Sarvam API key: ' SARVAM_API_KEY
echo
export SARVAM_API_KEY
cargo run --release
```

Open [localhost:4100](http://localhost:4100). To check that the library loaded, visit [the library information endpoint](http://localhost:4100/api/info) and look for a nonzero book count and the language list.

**Usage costs.** Sarvam requests use your account credits. By default, a local instance has no daily spending cap. To set one, export `KITABOLO_DAILY_RUPEES` before starting the server. Run `cargo run --release -- usage` to inspect recorded usage.

**Optional: prepare the books in advance.** With the key set, `cargo run --release -- prepare` makes the starter books ready for search by meaning. This makes paid embedding requests. Skip it to prepare books on demand.

## What to expect

- Recommendations and search results can be approximate. When book options are limited, results can include articles or external links. Check the source and availability before choosing.
- Answers use the open page, the pages just before it, earlier passages that name a character or share words with the question, and recent conversation. The model can draw on general knowledge and make mistakes. Kitabolo saves a position, not a record of every passage you have read.
- Speech recognition can miss short language changes or mistake background conversation for a request. You can type the same request or choose the language manually.

## Privacy and storage

**Kitabolo sends only what is said while you hold the button.** A screen reader that can only click hears one request, until you pause. Nearby voices during that request are part of it. The browser may keep the microphone ready for 30 seconds after a request, and sound from that time is thrown away. With **Always listen**, it sends speech clips to Sarvam for transcription, including nearby speech that it may later ignore, and sleep mode still listens for the wake phrase. **Mic off** goes back to holding the button. A spoken note is sent a second time, with the title of the open book, to be written down by Dictate. Kitabolo does not store the microphone recording.

| Where | What is kept or sent |
| --- | --- |
| Browser | The shelf, reading positions, bookmarks, notes, underlines, preferences, recent searches and up to 100 requests. Clearing site data removes the browser key used to access your uploads. |
| Kitabolo server | Uploaded books, scanned PDFs and cached articles, book pictures, translations and generated speech. Spoken replies can be cached too. The hosted app also logs visits: the time, the page or action, a shortened network address and the browser, but not what was said or typed. |
| Sarvam | Requests can include recent turns, book titles, preferences, page text, earlier passages that name a character or share words with your question, and images needed for transcription, indexing, translation, explanations, narration or choosing drawings or the look of a book. This includes text from books you add. See [Document AI data retention](https://docs.sarvam.ai/doc-ai/resources/data-retention). |
| Project Gutenberg | The server fetches books and their pictures from a mirror, so your browser does not contact it. |
| Search providers | Search terms can go to Wikimedia sites, StoryWeaver and configured web search providers. |

## Tests

Run the standard suite from the repository root.

```bash
cargo test --locked
```

The following optional tests send spoken-style **text** to Sarvam. They require the API key, consume credits and can vary between runs.

```bash
cargo test --test understanding -- --ignored --nocapture
```

For a manual check, open a book, start narration, interrupt with a question, then say “go on”. Check that the interrupted sentence resumes. Leave the book and reopen it from **My shelf** to check the saved position.

## Configuration

<details>
<summary>Hosting, spending limits and storage</summary>

The server listens on `127.0.0.1:4100`. Set `PORT` to change the port. For phone access, use an HTTPS reverse proxy on the server machine.

| Environment variable | Purpose |
| --- | --- |
| `KITABOLO_HOSTS` | Allow a public hostname such as `books.example.org`. Requires a daily spending limit. |
| `KITABOLO_DAILY_RUPEES` | Set the shared daily budget in rupees. The server records spending in `data/spent.json`. |
| `KITABOLO_SESSION_CREDITS` | Set a daily allowance per browser. With a shared cap, the default is 10 credits and each browser gets at most a quarter of that cap. |
| `KITABOLO_ADDRESS_HEADER` | Read the visitor address from a header such as `x-forwarded-for`. Configure the proxy to overwrite that header. Otherwise all visitors behind the proxy share one address limit. |
| `KITABOLO_PAGES` | Serve a custom frontend directory instead of the embedded files. |

A shared cap also limits spending per network address and on listening. Requests already sent can use credits even if the reader leaves. Usage records in `data/usage.jsonl` contain timing and cost information. Allow extra disk space for uploads, fetched books, indexes and cached audio.

</details>

<details>
<summary>Optional web search and larger libraries</summary>

Kitabolo can search Wikipedia, Wikisource, Wikibooks, Wikivoyage and StoryWeaver. For additional web links, run [RustXNG](https://github.com/RustXNG/RustXNG) at `http://127.0.0.1:29483` or set `KITABOLO_WEB_SEARCH` to its address. With `EXA_API_KEY` set, Kitabolo tries Exa first. Set `KITABOLO_CONTACT` to a contact email or website for Wikimedia requests.

For a larger local collection, [tools/pack.py](tools/pack.py) uses Python and PyArrow to convert Project Gutenberg texts from Parquet. Run setup first and back up your library before rebuilding the index.

```bash
python tools/pack.py books.parquet data/pg_catalog.csv more.jsonl
cargo run --release -- build data data/books.jsonl more.jsonl
```

</details>

## Sources and licence

The [catalogue filter](src/catalogue.rs) checks author and translator dates for Project Gutenberg editions and excludes uncertain translations, with a small set of manually reviewed exceptions. Wikimedia articles show their licence and link to their sources. Books and articles retain their respective licences.

Kitabolo’s code is available under the [MIT licence](LICENSE). The illustrations in *Alice’s Adventures in Wonderland* are by Sir John Tenniel, are in the public domain and come from [Project Gutenberg](https://www.gutenberg.org/ebooks/114). Other books show the pictures of their illustrated Project Gutenberg edition when its catalogue names an illustrator, and every illustrator it names died in 1965 or earlier. All fonts use the [SIL Open Font License](web/fonts/OFL.txt), which names each of them.
