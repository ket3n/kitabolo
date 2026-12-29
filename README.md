# Kitabolo

**A voice librarian for 10 Indian languages and English.**

[**Try Kitabolo**](https://kitabolo.taila2fe1e.ts.net/) · [**Watch the 90-second demo**](https://kitabolo.taila2fe1e.ts.net/demo/) · [15-second scene search](https://kitabolo.taila2fe1e.ts.net/demo/#scene) · [Download the videos on GitHub](https://github.com/ket3n/kitabolo/releases/tag/demo-1)

> “वो कहानी ढूँढो जिसमें बिल्ली गायब हो जाती है और सिर्फ़ उसकी मुस्कान रह जाती है।”
>
> “Find the story where the cat disappears and only its grin remains.”

You remember the scene, but the title has slipped your mind. Describe it to Kitabolo in Hindi. It can find the passage in an English copy of *Alice’s Adventures in Wonderland*, read it to you in Marathi and pause while you ask about the Cheshire Cat.

Kitabolo also helps you choose what to read when you have no particular book in mind. Tell it what you enjoy, bring your own books and come back to your place on **My shelf**.

Built for the **Read More Books** track of the [Sarvam Year-End Hackathon](https://www.sarvam.ai/year-end-hackathon).

## Try a reading session

Open the [live app](https://kitabolo.taila2fe1e.ts.net/) without an API key. Tap the librarian in the middle (**Hold to talk**), read what the microphone hears and turn it on. Then hold the button while you talk and let go to send. **Always listen** is for hands-free use. You can also choose **Type** or **Add a book**. A new reader can open *Alice’s Adventures in Wonderland* from the first screen. The hosted demo has a daily credit limit. If it is reached, the [recorded demo](https://github.com/ket3n/kitabolo/releases/tag/demo-1) is still available.

| Try saying | What to look for |
| --- | --- |
| “I feel like reading something funny.” | Kitabolo can ask a follow-up question or suggest something from the library. |
| “Find the cat that disappears and leaves its grin behind.” | Look for the matching page in *Alice’s Adventures in Wonderland*. You can also search by title. |
| “Open the first one.” | Kitabolo opens the first result, and fetches it first if needed. If prompted, choose **Read myself** or **Read to me**. |
| “मराठीत वाचून दाखव.” | Ask Kitabolo to read in Marathi. Follow the words as it speaks. |
| “What does ‘grin’ mean here?” | Pause for an explanation. You can also tap a word on the page. Choosing **Type** pauses narration too. |
| “Go on.” | Resume narration. Later, open **My shelf** in the same browser to continue. |

The examples are starting points. You can ask in your own words, refine a recommendation or change the pace. **Conversation** shows what Kitabolo heard, how it responded and which actions you can undo.

## Your library

- **Find a book.** Search by title, author, subject or a remembered scene. Kitabolo checks the local collection and can fetch eligible books from Project Gutenberg. Say “open Indian Home Rule and read it”, and it fetches the book if needed, opens it and starts reading. For books with no known free copy, you can follow a shop link or add your own copy. When the best-known books on a subject are only for sale, it also looks through the catalogue for free ones.
- **Bring your own reading.** Add an unlocked EPUB, PDF, text file, JPEG or PNG up to 30 MiB. Scanned PDFs can have up to 1,000 pages. Kitabolo processes pages as you go, so only processed pages are searchable.
- **Start with the story.** On the pages before it, choose **Start story** or say “skip the index” when Kitabolo knows where the story begins.
- **Read either way.** Turn pages, bookmark a passage and underline text in **Read myself**. In **Read to me**, change the speed, repeat a passage or ask about the open page. Each kind of book has a look of its own, with paper, heading letters and ornaments for adventure and sea stories, horror, fairy tales, romance, detective stories, science fiction and books about India. Page colours include white, pale yellow, old paper, green and night, from the menu or by asking.
- **Speak a note.** While reading, say “note that the captain is hiding from someone”. The tidied note gets a mark beside that place in the book. Tap the mark to read, change or remove it, or say “show my notes” to list the ones in the open book.
- **Keep your place.** The browser remembers reading positions, recent searches and preferences. You can inspect and remove preferences in **Conversation**.

### Languages

Hindi, Marathi, Tamil, Bengali, Telugu, Kannada, Gujarati, Punjabi, Malayalam, Odia and English. You can choose a language in the menu or ask for it. A longer sentence in another language can switch the conversation. An open book keeps its reading language until you ask to change it.

## How Kitabolo uses Sarvam

The browser sends the reader’s words together with the current screen and recent conversation. The Rust server uses that context to distinguish “the second one” on a results page from “a little slower” during narration. It can answer directly, ask a question, search the collection or return a sequence of reading controls.

| Reading task | Sarvam integration |
| --- | --- |
| Hear the reader | **Saaras** (`saaras:v4`) transcribes speech. **Prism** (`sarvam-prism`) helps identify the request and distinguish it from nearby conversation. It also checks that suggested books suit the request. For chapter openings and scenes along the way, it picks small drawings from a fixed set, and for a book outside the catalogue it picks the look of its pages. |
| Write down a note | **Dictate** (`POST /v2/dictate`) turns the recording into a clean note in the language spoken, without the “um”s or the request itself. If it cannot, the words the action planner understood are kept. |
| Hold a conversation | **Sarvam-105B** (`sarvam-105b`) plans actions, suggests books, introduces results, answers questions and translates text. `gemma4` is a fallback for selected requests. |
| Find a scene across languages | **EmbeddingGemma 2** (`embeddinggemma-2`) retrieves passages by meaning alongside a local full-text index. **Prism** then compares the likely pages and helps pick the one where the scene takes place. |
| Read a scan | **Document AI** (`sarvam-vision-v1`) extracts text from page images and scanned PDFs. |
| Read aloud | **Bulbul** (`bulbul:v4-flash`) produces narration and spoken replies. The browser follows the words during playback. |

Explore the [conversation logic](src/talk.rs), [action planner](src/agent.rs), [book and scene finder](src/finder.rs), [Sarvam client](src/sarvam.rs) and [browser API](docs/api.md).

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

**Optional scene indexing.** With the key set, `cargo run --release -- prepare` prepares the starter books for semantic search in advance. This makes paid embedding requests. Skip it to prepare books on demand.

## What to expect

- Scene matches and recommendations can be approximate. When book options are limited, results can include articles or external links. Check the source and availability before choosing.
- Answers use the open page and recent conversation. The model can draw on general knowledge and make mistakes. Kitabolo saves a position, not a record of every passage you have read.
- Speech recognition can miss short language changes or mistake background conversation for a request. You can type the same request or choose the language manually.

## Privacy and storage

**Kitabolo sends only what is said while you hold the button.** A screen reader that can only click hears one request, until you pause. Nearby voices during that request are part of it. The browser may keep the microphone ready for 30 seconds after a request, and sound from that time is thrown away. With **Always listen**, it sends speech clips to Sarvam for transcription, including nearby speech that it may later ignore, and sleep mode still listens for the wake phrase. **Mic off** goes back to holding the button. A spoken note is sent a second time, with the title of the open book, to be written down by Dictate. Kitabolo does not store the microphone recording.

| Where | What is kept or sent |
| --- | --- |
| Browser | The shelf, reading positions, bookmarks, notes, underlines, preferences, recent searches and up to 100 requests. Clearing site data removes the browser key used to access your uploads. |
| Kitabolo server | Uploaded books, scanned PDFs and cached articles, book pictures, translations and generated speech. Spoken replies can be cached too. |
| Sarvam | Requests can include recent turns, book titles, preferences, page text and images needed for transcription, indexing, translation, explanations, narration or choosing drawings or the look of a book. This includes text from books you add. See [Document AI data retention](https://docs.sarvam.ai/doc-ai/resources/data-retention). |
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

Kitabolo’s code is available under the [MIT licence](LICENSE). The illustrations in *Alice’s Adventures in Wonderland* are by Sir John Tenniel, are in the public domain and come from [Project Gutenberg](https://www.gutenberg.org/ebooks/114). Other books show the pictures of their illustrated Project Gutenberg edition when its catalogue names an illustrator, and every illustrator it names died in 1965 or earlier. Anek, Literata and Tiro Devanagari Hindi use the [SIL Open Font License](web/fonts/OFL.txt).
