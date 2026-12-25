# Kitabolo

**Say a scene. Read that page.**

Kitabolo is a voice librarian for people who want to read more books in their own Indian language. You describe a scene, such as "a cat that disappears until only its smile is left", in Hindi, Tamil, Marathi or any mix. It finds that page in a real book, shows it in your language and reads it aloud with you.

Built for the Sarvam Year-End Hackathon, in the Read More Books track.

## Status

In progress. It runs on your own computer today. The full voice guide in the interface, a public link and private shelves for each visitor are next.

## Setup

You need [Rust](https://rustup.rs) 1.91 or newer, Linux (macOS has not been tested), about 600 MB of disk space and a [Sarvam API key](https://dashboard.sarvam.ai).

```sh
git clone https://github.com/ket3n/kitabolo
cd kitabolo
cargo run --release -- setup
export SARVAM_API_KEY=your_key
cargo run --release
```

Open http://localhost:4100 and allow the microphone. `setup` downloads about 60 books from a Project Gutenberg mirror into `data/` and takes a few minutes.

## What works

- Describe a scene, name a book, or say you do not know what to read.
- Choose from up to three real pages, then read in one of nine languages.
- Listen while the words are highlighted. Tap a word for its meaning, or ask about the page.
- Turn pages, switch books and change the reading speed by voice, with no button to press.
- Add your own EPUB, PDF or text books and search inside them.
- If a book is missing and free to share, it is fetched while you wait. Otherwise you see where to find it.

## Your voice and your searches

While the microphone is on, Kitabolo hears everyone nearby. Your computer sends that speech to Sarvam to turn it into text, and does not keep the sound. When a scene is hard to place, a plain English version of it is searched on Wikipedia.

## How a scene becomes a page

1. Saaras writes down what you said.
2. Prism decides what you want and how sure it is, so talk that is not meant for the app can be ignored.
3. Sarvam-105B names the likely book and words from that page.
4. A full-text index, kept on disk and read through memory mapping, searches every page.
5. Sarvam-105B picks the page that shows the scene and translates it.
6. Bulbul reads it aloud.

## Sarvam models

| Model | Job |
| --- | --- |
| Saaras (`saaras:v4`) | Speech to text |
| Prism (`sarvam-prism`) | Understands commands |
| Sarvam-105B (`sarvam-105b`) | Recalls books, picks pages, translates, answers questions |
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

Books come from Project Gutenberg. A book is included only if every listed writer and translator died in 1965 or earlier, because copyright in India lasts 60 years after death. Books whose text names a translator missing from the catalogue are left out. This is an automatic check, not legal advice.
