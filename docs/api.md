# Building a page for Kitabolo

The server does the hearing, thinking, finding, translating and speaking. A page records sound, shows results and carries out steps. The page in `web/` is one example.

## Run your own page

- **A folder of finished files:** `KITABOLO_PAGES=path/to/dist cargo run --release`. Kitabolo then serves that folder at http://localhost:4100 instead of its own page. Addresses without a dot open `index.html`.
- **A development server,** such as Vite: send `/api` to Kitabolo and leave the host name as it is, because requests from other websites are refused.

```js
export default { server: { proxy: { "/api": { target: "http://localhost:4100", changeOrigin: false } } } };
```

Kitabolo answers only to `localhost` and `127.0.0.1`. To run it under another name, list that name in `KITABOLO_HOSTS`, separated by commas, and set `KITABOLO_DAILY_RUPEES`. The browser may load scripts, styles, fonts, sounds and pictures only from Kitabolo itself, and it ignores inline scripts, `<style>` blocks and `style` attributes in the HTML, so keep them in files.

Send the header `x-reader` with every request: 16 to 64 letters and digits, made once in the browser and kept. It is the reader's key to their own books, so keep it private.

## Reading aloud, step by step

1. `POST /api/hear` turns a sound clip into text.
2. `POST /api/ask` turns the text into something to do.
3. The page does it and shows `feedback`.
4. `GET /api/page/{id}/translate` brings the open page in the reader's language.
5. `POST /api/speak` reads one sentence aloud.

## Requests

### `POST /api/hear?language=hi-IN&hint=&long=1800&asleep=false`

The body is a WAV or WebM clip of at most 30 seconds, with its type in `content-type`. `long` is its length in milliseconds, `language` is the language the reader last spoke, and `hint` is the `hint` from the reply before.

```json
{"text": "पाँच पन्ने पीछे जाओ", "language": "hi-IN", "hint": "hi-IN", "call": null, "ms": 160}
```

- `language` is null when it is not one of the eleven. Then keep the usual one.
- `call` is `"sleep"` or `"wake"` when the reader only called the app. Do that at once and skip `/api/ask`.
- With `asleep=true`, `text` is empty unless the app was called by its name.

### `POST /api/ask`

```json
{
  "text": "two pages on and bigger letters", "language": "hi-IN", "voice": true, "chat": [], "agreed": null,
  "screen": {
    "open": "Dracula, page 27 of 316", "cards": [], "past": ["Emma: Jane Austen"], "aloud": true,
    "confirming": null, "last": null, "talk": null, "recent": ["Reader: go to page 27. Steps: page =27."], "back": "Results",
    "now": {"title": "Dracula", "page": 27, "of": 316, "language": "hi-IN", "speed": 1, "volume": 100, "letters": 0, "lights": true, "night": false, "paper": "white", "held": false}
  }
}
```

Only `text` and `language` are required, but the more of `screen` is filled in, the better it understands "a bit more", "the second one" or "no, not that".

| Field | What to send |
| --- | --- |
| `voice` | `true` for speech. Speech not meant for the app is then ignored. |
| `chat` | the conversation of the last few minutes as `[what the reader said, what was answered]`, oldest first, at most 8. After a search without words about it, the answer is an empty string. |
| `taste` | what the reader likes, as `{"likes": [], "avoids": []}`, at most 8 of each. It comes from `/api/taste`. |
| `meant` | true when the reader pressed a button to speak, so the words are never taken for talk in the room |
| `agreed` | the kind of request the reader said yes to, or `"find"` to carry out a `find` step |
| `open` | the title, page and page count of the open book, or null |
| `cards` | the results on the screen, in order, so "the second one" works. At most 12. |
| `past` | what is on the shelf, newest first, as `title: author`, with `, open now` after the one that is open, and `, never opened, found earlier for: words` after one that was only found. At most 12. |
| `confirming` | the question on the screen that waits for yes or no |
| `last` | what the app did last, if it can still be undone |
| `talk` | the last thing the app said back and the words it answered, as `Reader: … Kitabolo: …`, for about 45 seconds, or null |
| `search` | the words of the search whose results are on the screen, so that "something shorter" changes it, or null |
| `search_kind` | the `intent.kind` of that search, so that a change to a search for articles still finds articles |
| `back` | the name of the screen that going back leads to, or null |
| `now.held` | true while the book is shown as pages to read by oneself |
| `recent` | up to 6 lines, `Reader: words. Steps: wrote.`, using `wrote` from earlier replies |

The reply always has `act` and `intent`:

| `act` | Meaning |
| --- | --- |
| `ignore` | It was not meant for the app. Go on as before. |
| `reply` | Show and speak `text`. |
| `check` | Ask the reader yes or no first. On yes, carry out `steps`, or ask again with `agreed` set to `intent.kind` if there are none. |
| `do` | Use whichever of the fields below are there. |

- `steps`: carry these out in order.
- `question` and `answers`: say this to the reader and offer the answers. It is the librarian talking, so `answers` may be empty. Send what the reader says next as a new request, with this exchange in `chat`.
- `cards`: pages of books. `scene` is the paragraph to open at, and `why` is a reason when there is one.
- `pieces`: articles and links. One with a `site` opens with `/api/article`, and `minutes` is about how long it takes to read. Any other opens its `url` on its own website.
- `read`: true when the reader also asked to hear what is found, such as "tell me the story in which…".
- `silent`: true when the sites for articles did not answer, so an empty list does not mean that there is nothing.
- `missing`: a list of books that are not here. If `add` is a number, `/api/bring` can fetch that one. If it is null, no free copy is known, and `buy` lists shops as `{"shop": "Amazon", "url": "…"}`. Each `url` is the search page of that shop for this title and writer.
- `asked`: the whole wish, when the words only changed the last search. Send it as `search` next time, and as `text` to `/api/more`.
- `wish`: the whole wish, gathered from the conversation. Use it as `search` and as `text` for `/api/more`, like `asked`.
- `asked_for`: the book requested by name, for example `{"title":"Emma","open":true,"read":true,"list":"missing","at":0}`, or null if no named book was found. Use the zero-based `at` in `list` (`cards`, `missing` or `pieces`) before reordering results. Titles can be shared by different books. Only open or read a missing book if it has a numeric `add`.
- `exact`: false when only the book was found, not the page. With `intent.kind` `book` it means that the scene was not found and these are similar books.
- `beyond`: `asked` and `of`, with `act` `check` and `intent.kind` `beyond`, when the open book has no such page. The step opens its last page.
- `unread`: scanned books of the reader that were searched only in part, with `scan.read` and `scan.pages`.
- none of these: `intent.kind` is the answer, such as `yes`, `no`, `pick` with `intent.item`, or `question`.

#### Steps

`page`, `chapter`, `speed`, `volume` and `letters` carry `to` or `by`. Speed is 0.7 to 1.3, volume 10 to 100 and letters -3 to 6, and the server keeps values inside that. `page` can also carry `part`, a percentage, or `last`, the pages before the last one. `language`, `lights`, `night`, `paper` (`white`, `warm`, `old`, `green`, or `book` for the look that suits the open book) and `pick` carry `to`. `find`, `open` and `explain` carry `text`, and so does `remove`, where null means the open book. `note` carries `text`, what to write beside the open place, or null when the reader has not said it yet: then ask. For a spoken note, `/api/note` writes the clip down better. `define` carries `text`, a word on the open page: send it to `/api/answer` with its `sentence`. The rest are plain: `read`, `again`, `stop`, `myself` (pages to read by oneself), `bookmark`, `notes` (the notes in the open book), `original`, `library`, `finished`, `home`, `goback` (the screen before), `more` (further results), `searches` (what was asked before), `add` (a book of their own), `help`, `close`, `done`, `sleep`, `mute`, `undo` and `story` (leave the index or preface for the story of the open book).

#### Feedback

Every reply with steps has `feedback`, so that the reader can see what was done:

```json
{
  "did": [
    {"do": "page", "from": 27, "to": 29, "of": 316, "limit": false},
    {"do": "letters", "from": 0, "to": 1, "limit": false}
  ],
  "undo": [{"do": "letters", "to": 0}, {"do": "page", "to": 27}]
}
```

- `limit` is true when it could not go as far as was asked, such as past the last page.
- One page forward or back with `now.held` has `"unit": "leaf"` and no `from` or `to`, because only the page knows how much text a leaf holds.
- `undo` holds the steps that put everything back. It is null when nothing changed or when a step left the page, such as `find`, `open`, `chapter` or `story`. For those, the page keeps what it showed before.
- The values come from `screen.now`, so send it with every request.

### Books and pages

| Request | Reply |
| --- | --- |
| `GET /api/page/{id}` | `title`, `author`, `number`, `of`, `language`, `url`, `parts`, each a list of paragraphs, and `heads`, the numbers of the paragraphs that are headings, counted through all parts. `pictures` names an original illustration for each heading or first paragraph of a scene that has one: a file in `/sketch/`, or an address that begins with `/picture/`. `title_at` is the paragraph with the book's title on the first page of a book without chapters there, or null. `listed` says that the headings come from the book itself, such as its list of contents. `drawn_at` is a paragraph far from any heading that can have a small drawing, or null. The lines of a poem are parted by the character U+000B inside their paragraph, also in a translation. The first page of an article also has `minutes` and `contents`, all its headings as `id`, `i` and `text`. The next page is `id + 1`. `scan` is true for a page of a scanned PDF, and `state` says whether its words are here. See [Scanned books](#scanned-books). |
| `GET /api/page/{id}/translate?language=ta-IN` | one JSON line for each part as it is ready: `{"part": 0, "lines": ["…"]}`, or `error` and `code`. Parts can arrive in any order. Add `&ahead=true` for a page that the reader has not reached, so that it does not hold up others, and drop the request when the page is no longer wanted. |
| `GET /api/page/{id}/part/{part}?language=ta-IN` | the lines of one part, to try again |
| `GET /api/page/{id}/go/{to}` | `id` and `scene` of a chapter, where `to` is `start`, `next` or `back`, or null. Add `?scene=` with the paragraph the reader is at to find a chapter further down the same page. It is also null when a page on the way has not been read yet. |
| `GET /api/page/{id}/go/story` | Where the story of that book itself begins: `id`, `scene` with its first paragraph, and `heading` with the paragraph of the chapter heading on the same page, or null, and `top` with the first of the headings directly above the story. The whole answer is null when the place is not known. Nothing is guessed and no page is read for it. |
| `GET /api/page/{id}/contents?language=ta-IN` | the names of an article's parts in that language, in the order of `contents`. Ask with the first page. |
| `GET /picture/{book}/{mark}` | an illustration of a book from Project Gutenberg, as `pictures` names it. It is fetched once and kept while there is room. |
| `GET /api/page/{id}/look` | `look`, the kind of look that suits the book: `sea`, `dark`, `tale`, `heart`, `clue`, `star`, `india` or null. It comes from the subjects in the catalogue. A book that is not listed there is asked about once with Prism, and the answer is kept. |
| `GET /api/page/{id}/sketch?scene=4` | `sketch`, the name of the drawing in `/sketch/` that suits the chapter or book named in that paragraph, or the scene that begins there, or null. The choice is made once and then kept. Without one, the page shows `book` for a numbered chapter. |
| `GET /api/page/{id}/chapter?scene=4` | `title` of the chapter that paragraph is in, and `next`, the page where the next one starts. Either can be null. |
| `POST /api/introduce` with `wish`, `language`, `results` | what to say about the first results, at most 5, each with `title`, `by`, `why` and `way`: `here`, `bring`, `shop` or `site`. Only those that can be opened, `here` and `bring`, are named. Show the results first and ask for this afterwards. `near: true` says that they only come close, `opens: true` that the only one is opened next, and `sold` is the title of a book that was asked for and is only for sale. A result can also have `minutes`, the time it takes to read, which is spoken of only with `timed: true`: pass on `intent.timed`, which says that the reader named a time. |
| `POST /api/note?title=` with a WAV clip of at most 30 seconds | `text`, the note without fillers and without the request around it, in the language spoken, or null when it could not be tidied. `title` is that of the open book. Keep it on the page: the server does not. |
| `POST /api/taste` with `text`, `language`, `taste` | the note about the reader's taste with what they just said. Ask for it when `intent.taste` is true, and keep it on the page. |
| `POST /api/more` with `text`, `language`, `kind`, `plan`, `seen`, `taste` | further `cards`, `pieces` and a list of `missing` books for an earlier search. `kind` is its `intent.kind`, `plan` comes from its reply, and `seen` has the `pages`, `titles` and `urls` already shown, at most 100 of each. The reply excludes results in `seen`. Show and speak `said` unchanged. It gives the number added and the first new title, in words that `/api/speak` accepts. When all lists are empty, there are no more results and `said` is null. |
| `POST /api/article` with `site`, `language`, `title` from a piece | the first page of the article |
| `POST /api/bring` with `id`, `text`, `language`, `plan`, `wanted` | fetches a missing book: `cards` and `exact`. `id` is the `add` of a missing book, `plan` comes from the reply and `wanted` is its `intent.kind`. |
| `POST /api/answer` with `page`, `text`, `language` | `text`, an answer from the page. Add `sentence` to get the meaning of a word in it. When that word is a character's name, the answer says who they are instead. Add `chat`, as in `/api/ask`, so that it can follow the talk. Add `upto` with `i`, the last paragraph the reader has seen, counted from 0, `share`, how much of it from 0 to 1, and `page`, the page of that paragraph when it is another one. The answer then avoids what comes later in the book, and knows the characters it names from the pages before. |
| `GET /api/library`, `POST /api/library?name=file.pdf`, `DELETE /api/library/{id}` | the reader's own books: list, add, remove. Each has `book`, `title`, `author`, `language`, `pages`, `first`, `id` and `scene`, and `scan` for a scanned PDF. Open it at `id`, and remove it with `book`. A file can have 30 MB, and a reader 30 books and 60 MB in total. |
| `GET /api/spent` | `used`, the credits this reader has used today, and `most`, or null without a limit. Ask again a moment after a request that costs something. |
| `GET /api/info`, `GET /api/labels?language=ta-IN` | the languages, `hello`, the greeting of the first screen in each of them, and `examples`, a few books that can be opened with one tap; and all words of the page in that language. `{title}` and the like stand for a value. One with a `site` is an original story in its own language: send its `site`, `language` and `name` as `title` to `/api/article`, which replies with the same `url`. |

### Scanned books

A scanned PDF opens after its first page is read. The other pages are read when the reader gets to them, for ₹0.50 each, and only once. The page numbers are those of the PDF. Adding a scan reads one page, or up to three if it starts with blank ones. After that, pages are read only by the two `POST` requests below.

| `state` | Meaning |
| --- | --- |
| `ready` | The words are in `parts`. Every page of other books is ready. |
| `unread` | Not read yet. `parts` is empty. |
| `reading` | It was sent to Sarvam. |
| `blank` | There are no words on this page. |
| `failed` | The words could not be read. Only a request with `again` tries it once more, for another ₹0.50. |

| Request | Reply |
| --- | --- |
| `POST /api/page/{id}/read` with `ahead`, `again` | Reads this page if needed, in about 2 seconds, and replies like `GET /api/page/{id}`. `ahead` is 0, 1 or 2 more pages to read in the background. They stop when the reader opens another page. Set `again` to true only when the reader asks to try a failed page once more. |
| `POST /api/library/{book}/scan` with `rupees` | Reads all the pages that are left. Send the price the reader said yes to. |
| `DELETE /api/library/{book}/scan` | Stops that. Pages already read are kept. |

Send this for every page of a scan the reader opens, first with `ahead` 0. It costs nothing for a page that is ready, and it stops the pages ahead of the page they left. After about 4 seconds on the page, send it again with `ahead` 2, so that skipping through pages costs little.

In the library, `scan` is `{"read": 7, "failed": 0, "pages": 100, "rupees": 46.5, "reading": false}`, or null for other books. `rupees` is the price of the pages that are left, and `reading` is true while all of them are being read.

When the reader looks for a scene, the reply of `/api/ask` has `unread`: the scans that could be searched only in part, each with `book`, `title` and the same `scan`. Use it to say "I searched 7 of 100 pages. Shall I read the rest for ₹46.50?" If `rupees` is 0, the missing pages could not be read, so do not offer it.

### `POST /api/speak`

Send `text`, `language` and, for words from a page, `page`. The reply has `audio`, a data address to play, and `words`, the second at which each word starts, for lighting them up. It speaks only text that came from a page, an answer this reader got or the labels, at most 600 letters at a time.

## When something fails

Failed requests have `error` in English and a `code`. The labels have a sentence for each code in every language.

| `code` | Meaning |
| --- | --- |
| `slow` | too many requests in a minute from this reader or this network address |
| `session` | the credits of this reader are used up for today |
| `network` | the people at this network address have used their half for today |
| `used`, `quiet` | today's credit is used up, or only the part for listening |
| `busy` | Sarvam is busy, or there is no room |
| `full`, `long` | the reader's library is full, or the book is too long |
| `unscanned`, `blank`, `unclear` | this page of a scan has not been read yet, is empty, or could not be read |
| `trouble` | anything else |
