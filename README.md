# Kitabolo

**Your personal librarian. Talk to it, and it finds your next book, keeps your shelf and reads to you in your own language.**

Kitabolo is for people who want to read more in their own Indian language. Say hello, tell it what you feel like reading, or say that you do not know, and it helps you choose, as a librarian would. It finds books by title, writer or subject, or by a scene you half remember, such as "a cat that disappears until only its smile is left". It brings free books in while you wait, keeps them on your shelf with your own books, remembers where you stopped, and reads aloud in one of eleven languages while you control everything by voice.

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

Open http://localhost:4100, tap "Tap to wake Kitabolo", allow the microphone and start talking. You can also type. `setup` downloads about 60 books from a Project Gutenberg mirror into `data/` and takes a few minutes.

To find scenes better from the first request, also run `cargo run --release -- prepare` once with the key set. It takes a few minutes and costs about ₹20 of Sarvam credit. Without it, each book is prepared in the background the first time a scene in it is asked for.

## What works

- Talk with it as with a person. Ask what a novella is, which of two writers it prefers, or how to read more, and it answers. When your wish is still open it asks one short question, when it is clear it looks, and when you do not know it chooses for you.
- Go on talking afterwards. It says which of the results it would take and why, answers questions about them, and talks about the open book without closing it. It remembers the last few minutes of the conversation. It can be wrong about facts, so check what matters.
- Ask for anything to read. Books come first:
  - **a title, a writer, a kind of story or a subject**: books that are here, and free ones from Project Gutenberg that it can bring in
  - **a scene you remember**: the books it may be from, each opening at the page where it happens
  - **an article or news**: articles from Wikipedia, guides from Wikibooks and Wikivoyage, and links to other websites
  - **a book with no free copy that it knows of**: links that search for it at Amazon, Flipkart and Google Play, and a way to add a copy that you have
- Change what you asked for without starting again: "something shorter", "not so sad", "by an Indian writer".
- Tell it once what you like and what you never want to read. It keeps a short note of that, uses it when it chooses books, and shows it in "Conversation", where you can take things off. The note and the books it found for you earlier are kept only in your browser, so "open that fisherman book I found last week" works too.
- When no book fits, it looks for articles and for Indian originals on Wikisource, such as Premchand's "ईदगाह".
- Read it in Hindi, Marathi, Tamil, Bengali, Telugu, Kannada, Gujarati, Punjabi, Malayalam, Odia or English. Articles are often fetched in English, where there is more to read, and translated. Works first written in an Indian language are offered in the original when it is found.
- Change the language you speak at any time. Kitabolo notices it after a short sentence, and answers and shows the page in it, without being told. One or two short words by themselves, such as "next page", usually change nothing. A language that you ask for or choose in the menu stays until you begin to speak another one. An open book stays in its language until you ask to change it.
- Send it to sleep with "Kitabolo, stop" or "Kitabolo, bandh ho jao", and wake it with "Kitabolo, suno", in any of the eleven languages. The word "Listening" at the bottom does the same when you tap it. The usual calls are matched by their sound, without a language model.
- Choose how to read. "Read myself" is a book in your hands, with pages that turn, a bookmark and underlines. "Read to me" reads aloud and follows the voice with a line under the words. An article is one long page with its parts listed beside it and the minutes that are left.
- Tap a word for its meaning, or ask about the page.
- See what you can say on every screen, just above the controls. "Help" opens the full list of examples, and tapping one does the same as saying it.
- See your last request, what it really did and a way to take back only that. "Conversation" shows all of them with the full answers. They are kept only in your browser.
- Do all of it by voice, in your own words, with no button to press. The examples are only a start, and there is no list to learn: "go back five pages and read slower", "take me to the middle", "open the second one in Marathi".
- When Kitabolo does not understand, or cannot do something, it says so aloud, asks a short question and then goes on reading.
- See all your searches again with what they found, and ask for more results without repeats. The list is kept only in your browser.
- Keep reading while the room talks. Kitabolo tries to ignore speech that is not meant for it, and asks when it is unsure. So far this is tested with typed phrases, not with real voices in a noisy room.
- Add your own EPUB, PDF or text books, a scanned PDF of up to 1,000 pages, or a photo of a printed page. A scan opens as soon as its first page is read. Kitabolo reads the next two pages while you read, and other pages when you open them. The page numbers are those of the PDF. In a scan you can search only the pages read so far. In all your books you can ask for a scene in one language and find it in a book in another. Only your browser can open your books.
- No file of your own yet? "Add a book" lists sites with free ebooks, such as Project Gutenberg, Standard Ebooks and Wikisource, and shops. A bought ebook opens only if its file is not locked.
- Turn pages as fast as you like. Kitabolo keeps its requests under what Sarvam allows in a minute, puts the page you are on first, drops pages you have already passed, and asks a second model when the first one is full. If a translation is still slow, you see the original until it arrives.
- Find the books and articles you opened, and the books you added, on one shelf, each with how far you are.

## Your voice and your searches

While the microphone is on, Kitabolo hears everyone nearby. Your computer sends that speech to Sarvam to turn it into text, and does not keep the sound. Kitabolo decides whether words were meant for it only after they reach Sarvam, so talk it ignores is sent too. Clips under three seconds are sent twice, to catch both short commands and a change of language.

Each request also carries what is needed to understand it:

- the open book, page and settings, and any pages just found
- up to four requests and up to eight turns of the conversation from the last ten minutes, so that "a little more" or "yes, find it" makes sense
- the titles, writers and first words of the results, so that it can tell you about them
- the titles and authors of the last eight books and articles on your shelf, and of up to four older ones, or ones it found before, that your words may be about, with the words you searched with when it found them
- the short note about your taste, if there is one, and the words of the search whose results are on the screen
- the titles and authors of books you added yourself

When you ask for something to read, the search words go to Wikipedia and its sister sites, to StoryWeaver for children's stories, and to Exa or RustXNG if you set them up. Your voice and name do not.

When Kitabolo sleeps, it still sends nearby speech to Sarvam, because that is how it hears its own name. It drops everything else at once. Choose "Turn microphone off" to stop completely; then only the button can wake it.

Your searches stay in your browser until you clear them. So do your last 100 requests, your shelf, your bookmarks and your underlines. Articles you open, translated pages and everything Kitabolo says aloud, including its replies to you, are saved on the computer that runs it, so the same words are not paid for twice.

Books you add are stored on that computer too. Their text goes to Sarvam once, to get them ready for search, and parts of it again when Kitabolo translates, explains or reads them aloud. The PDF of a scan is kept as well until you remove the book. Photos and the scanned pages you reach are sent to Sarvam to be read. Sarvam keeps them and the results for 45 days by default, according to its [documentation](https://docs.sarvam.ai/doc-ai/resources/data-retention).

When a scene is hard to place, a plain English version of it is searched on Wikipedia.

## How a request becomes a page

1. Saaras writes down what you said.
2. Prism decides whether it was meant for the app and how sure it is, so other talk can be ignored.
3. At the same time, Sarvam-105B turns your words into steps for the page, using what is on the screen and what you said before.
4. If it is not a command, Sarvam-105B decides with the whole conversation what a librarian would do: answer, ask one question, or look for something. When it has looked, it tells you about the results.
5. For a title, a writer or a subject, Sarvam-105B names books, and Kitabolo checks which are here, which are free to bring in and which are for sale. For an article, it chooses the sites and the search words, searches them all at once and picks what suits you.
6. For a scene, Sarvam-105B names the likely book and words from that page.
7. A full-text index, kept on disk and read through memory mapping, searches every page by its words. EmbeddingGemma finds pages by their meaning, in any of the languages, in the books that are prepared.
8. Sarvam-105B picks the page that shows the scene and translates it.
9. Bulbul reads it aloud.

## Web search (optional)

Without anything else, Kitabolo searches Wikipedia, Wikisource, Wikibooks, Wikivoyage and, for children's stories, StoryWeaver. None of them needs a key or payment. To add links to other websites, also for free, run [RustXNG](https://github.com/RustXNG/RustXNG) beside it:

```sh
cargo install rustxng --locked
rustxng
```

Kitabolo looks for it at `http://127.0.0.1:29483`. Set `KITABOLO_WEB_SEARCH` to use another address. If you already have a free [Exa](https://exa.ai) key, set `EXA_API_KEY` and Kitabolo asks Exa first and RustXNG when Exa fails. It is not needed. Other websites are only linked to, because their text usually belongs to someone. StoryWeaver stories are free to share, but its text needs a login, so they are links too.

Set `KITABOLO_CONTACT` to your email or website if you run Kitabolo for others. Wikipedia asks for this and may slow down programs that do not say who runs them.

## Limits for a shared server

See how long each step took and what it cost with `cargo run --release -- usage`. The notes are kept in `data/usage.jsonl` and never hold what was said or read.

A request that was sent to Sarvam counts even if the visitor leaves before the answer. What it costs at most is set aside first, so many requests at once cannot pass the limit together.

Reading a scanned page costs ₹0.50, once. Adding a scan reads only its first page, or up to three if it starts with blank ones. Pages of typed text cost nothing. A page with a large picture counts as scanned unless it has a full page of text with it. In a typed PDF of more than 1,000 pages, pages that are pictures are left out.

Set `KITABOLO_DAILY_RUPEES` to stop calling Sarvam once that much is spent in a day. Each visitor has 10 credits for a day in one browser, but never more than a quarter of the daily limit. Set `KITABOLO_SESSION_CREDITS` for another number, also without a daily limit. A credit is ₹1. The page shows how many are used, says when few are left, and stops when they are gone. Clearing the browser starts a new count, so everyone at one network address together can use half of the daily limit, and listening at most 40%. Use at least ₹5, because a long sentence sets up to ₹1.20 aside before it is read aloud, and that must fit in one visitor's credits. Pages that were already translated or read aloud keep working while they are still saved. Without either setting there is no spending limit, only a limit on requests per minute.

What was spent is kept in `data/spent.json` and survives a restart. Visitors and addresses are in it only as scrambled names that change every day. With a limit set, Kitabolo also stops spending when it cannot save this file, and it does not start with a damaged one.

Kitabolo answers only at `localhost` and `127.0.0.1`. To run it under another name, put a proxy with HTTPS in front of it on the same computer and set:

- `KITABOLO_HOSTS=books.example.org`: the name. Kitabolo then starts only with a daily limit.
- `KITABOLO_ADDRESS_HEADER=x-forwarded-for`: the header in which your proxy writes the visitor's address. The proxy must set it itself, or visitors can make up an address. Without it, all visitors count as one address.

Beside the library, Kitabolo keeps at most about 5 GB: 2 GB of readers' own books, and 1 GB each of fetched books and articles, of numbers for finding pages by meaning, and of translations and voices. When the last part is full, what was not used for longest is removed and made again when someone asks.

## Sarvam models

| Model | Job |
| --- | --- |
| Saaras (`saaras:v4`) | Speech to text |
| Prism (`sarvam-prism`) | Decides if speech is for the app and what kind of request it is |
| Sarvam-105B (`sarvam-105b`) | Turns speech into steps, holds the conversation, recalls books, chooses what to search and offer, translates, answers questions |
| Gemma 4 (`gemma4`), on Sarvam | Takes over the same work when Sarvam-105B has no room for more requests in this minute, or gave an unusable translation |
| EmbeddingGemma 2 (`embeddinggemma-2`), on Sarvam | Finds pages by meaning across languages |
| Sarvam Vision (`sarvam-vision-v1`) | Reads photos and scanned books |
| Bulbul (`bulbul:v4-flash`) | Reads aloud |

## Build your own page

The page in `web/` is plain HTML, CSS and JavaScript, with no framework and no build step. It is separate from the server. [docs/api.md](docs/api.md) explains every request, and `KITABOLO_PAGES=folder` serves a page of your own.

## Tests

```sh
cargo test
cargo test --test understanding -- --ignored --nocapture
```

The second command calls Sarvam, which costs credit, and checks what the app understands from spoken-style phrases in all eleven languages and Hinglish. The room talk test gets about 120 of 131 right, close to its target of 93%, so it can fail. Most of the misses are words like "be quiet" that were said to someone in the room.

## More books

`setup` is enough to try the app. For a larger library, `tools/pack.py` (needs `pyarrow`) turns a Parquet file of Project Gutenberg texts, such as the `sedthh/gutenberg_english` dataset, into the format that `build` reads:

```sh
python tools/pack.py books.parquet data/pg_catalog.csv more.jsonl
cargo run --release -- build data data/books.jsonl more.jsonl
```

## Books and rights

Articles that open inside Kitabolo come from Wikimedia sites, whose text can be shared under free licences, mostly CC BY-SA 4.0. Each page names its site and links to the original.

Books come from Project Gutenberg. A book is included only if every listed writer and translator died in 1965 or earlier, because copyright in India lasts 60 years after death. Books that seem to have an unnamed translator are left out, except a few editions checked by hand and listed in `src/catalogue.rs`. This is an automatic check, not legal advice.

## Licence

The code is under the [MIT licence](LICENSE). The fonts Anek, Literata and Tiro Devanagari Hindi are under the [SIL Open Font License](web/fonts/OFL.txt). Books and articles keep their own rights, as described above.
