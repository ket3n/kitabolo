# Kitabolo

**Say a scene. Read that page.**

Kitabolo is a voice librarian for people who want to read more books in their own Indian language. You describe a scene, such as "a cat that disappears until only its smile is left", in Hindi, Tamil, Marathi or any mix. It finds that page in a real book, shows it in your language and reads it aloud with you.

Built for the Sarvam Year-End Hackathon, in the Read More Books track.

## Status

In progress. It runs on your own computer today, in a desktop browser. A public link is next.

## Setup

You need [Rust](https://rustup.rs) 1.91 or newer, Linux (macOS has not been tested), about 600 MB of disk space and a [Sarvam API key](https://dashboard.sarvam.ai).

```sh
git clone https://github.com/ket3n/kitabolo
cd kitabolo
cargo run --release -- setup
export SARVAM_API_KEY=your_key
cargo run --release
```

Open http://localhost:4100, tap the red book and allow the microphone. The three example scenes on the first screen read themselves aloud even without a key or a microphone. `setup` downloads about 60 books from a Project Gutenberg mirror into `data/` and takes a few minutes.

## What works

- Describe a scene, name a book, or say you do not know what to read.
- Choose from up to three real pages, then read in one of nine languages.
- Listen while the words are highlighted. Tap a word for its meaning, or ask about the page.
- Do all of it by voice, in your own words, with no button to press. There is no list of commands to learn: "go back five pages and read slower", "take me to the middle", "open the second one in Marathi".
- When Kitabolo does not understand, or cannot do something, it says so aloud, asks a short question and then goes on reading.
- See what you said before in the help window. The list is kept only in your browser.
- Keep reading while the room talks. Kitabolo tries to ignore speech that is not meant for it, and asks when it is unsure. So far this is tested with typed phrases, not with real voices in a noisy room.
- Add your own EPUB, PDF or text books and search inside them. Only your browser can open them.
- Find the books you opened and the scenes you finished in one library.
- If a book is missing and free to share, it is fetched while you wait. Otherwise you see where to find it.

## Your voice and your searches

While the microphone is on, Kitabolo hears everyone nearby. Your computer sends that speech to Sarvam to turn it into text, and does not keep the sound. Kitabolo decides whether words were meant for it only after they reach Sarvam, so talk it ignores is sent too.

Each request also carries what is needed to understand it:

- the open book, page and settings, and any pages just found
- up to four requests from the last ten minutes, so that "a little more" makes sense
- the titles of up to ten books you read before, with the words you used to find them
- the titles and authors of books you added yourself

The history of requests stays in your browser until you clear it. Translated pages and everything Kitabolo says aloud, including its replies to you, are saved on the computer that runs it, so the same words are not paid for twice.

Books you add are stored on that computer too. Parts of their text go to Sarvam when Kitabolo searches, translates, explains or reads them aloud.

When a scene is hard to place, a plain English version of it is searched on Wikipedia.

## How a scene becomes a page

1. Saaras writes down what you said.
2. Prism decides whether it was meant for the app and how sure it is, so other talk can be ignored.
3. At the same time, Sarvam-105B turns your words into steps for the page, using what is on the screen and what you said before.
4. For a new scene, Sarvam-105B names the likely book and words from that page.
5. A full-text index, kept on disk and read through memory mapping, searches every page.
6. Sarvam-105B picks the page that shows the scene and translates it.
7. Bulbul reads it aloud.

## Limits for a shared server

Set `KITABOLO_DAILY_RUPEES` to stop calling Sarvam once that much is spent in a day. One visitor can use a quarter of it, and listening can use at most 40%. Examples and pages that were already opened keep working. Without it there is no spending limit, only a limit on requests per minute.

## Sarvam models

| Model | Job |
| --- | --- |
| Saaras (`saaras:v4`) | Speech to text |
| Prism (`sarvam-prism`) | Decides if speech is for the app, and what kind of request it is |
| Sarvam-105B (`sarvam-105b`) | Turns speech into steps, talks back, recalls books, picks pages, translates, answers questions |
| Bulbul (`bulbul:v4-flash`) | Reads aloud |

## Tests

```sh
cargo test
cargo test --test understanding -- --ignored --nocapture
```

The second command calls Sarvam and checks what the app understands from spoken-style phrases in Hindi, Hinglish, Marathi, Tamil, Bengali, Telugu and Gujarati.

## More books

`setup` is enough to try the app. For a larger library, `tools/pack.py` (needs `pyarrow`) turns a Parquet file of Project Gutenberg texts, such as the `sedthh/gutenberg_english` dataset, into the format that `build` reads:

```sh
python tools/pack.py books.parquet data/pg_catalog.csv more.jsonl
cargo run --release -- build data data/books.jsonl more.jsonl
```

## Books and rights

Books come from Project Gutenberg. A book is included only if every listed writer and translator died in 1965 or earlier, because copyright in India lasts 60 years after death. Books that seem to have an unnamed translator are left out, except a few editions checked by hand and listed in `src/catalogue.rs`. This is an automatic check, not legal advice.
