# site

[![M8ven Score](https://m8ven.ai/badge/mcp/shelf-books/site)](https://m8ven.ai/mcp/shelf-books/site?s=readme)
[![mcptry](https://mcptry.com/badge/bid.shlf/books)](https://mcptry.com/servers/bid.shlf/books)
[![OpenSSF Best Practices](https://www.bestpractices.dev/projects/18790/badge)](https://www.bestpractices.dev/projects/18790)

shlf.bid: the book pages and API of [Shelf](https://github.com/shelf-books/android), one of the
largest open book catalogues, in one Rust binary.

<p align="center">
<picture>
<source media="(prefers-color-scheme: dark)" srcset=".github/assets/dark/home.webp">
<img src=".github/assets/light/home.webp" alt="Start page of shlf.bid: book search and popular books">
</picture>
</p>

<p align="center">
<a href="https://shlf.bid/tag/fiction/en"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/dark/fiction.webp"><img src=".github/assets/light/fiction.webp" width="24%" alt="Fiction"></picture></a>
<a href="https://shlf.bid/tag/history/en"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/dark/history.webp"><img src=".github/assets/light/history.webp" width="24%" alt="History"></picture></a>
<a href="https://shlf.bid/tag/biography/en"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/dark/biography.webp"><img src=".github/assets/light/biography.webp" width="24%" alt="Biography"></picture></a>
<a href="https://shlf.bid/tag/science/en"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/dark/science.webp"><img src=".github/assets/light/science.webp" width="24%" alt="Science"></picture></a>
<br>
<a href="https://shlf.bid/tag/art/en"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/dark/art.webp"><img src=".github/assets/light/art.webp" width="24%" alt="Art"></picture></a>
<a href="https://shlf.bid/tag/nature/en"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/dark/nature.webp"><img src=".github/assets/light/nature.webp" width="24%" alt="Nature"></picture></a>
<a href="https://shlf.bid/tag/cooking/en"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/dark/cooking.webp"><img src=".github/assets/light/cooking.webp" width="24%" alt="Cooking"></picture></a>
<a href="https://shlf.bid/tag/travel/en"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/dark/travel.webp"><img src=".github/assets/light/travel.webp" width="24%" alt="Travel"></picture></a>
</p>

## Run

```sh
site <data dir> <address>       # e.g. site /var/lib/shelf 127.0.0.1:8007
```

The data dir holds `edits/`, `covers/` and `sitemaps/`. Without arguments it serves on
`SITE_LISTEN` (default `127.0.0.1:8080`) from the current directory.

| Setting | Default | Holds |
| --- | --- | --- |
| `CATALOGUE` | `/srv/shelf/.catalogue` | The books.bin release, as dl.shlf.bid serves it |
| `CRAWL` | `/srv/shelf/crawl/current` | The crawl dump |

Both are checked every 30 seconds and swapped in without a restart.

## API

The API is described at [shlf.bid/api](https://shlf.bid/api), with every request at
[shlf.bid/docs](https://shlf.bid/docs) and as a Postman collection, also to import as
[postman.json](https://github.com/shelf-books/bookinfo/blob/main/postman.json).

[`openapi.json`](https://shlf.bid/openapi.json) describes every request and field in the
OpenAPI 3.1 format, to generate a client or give to an AI assistant.

[![Run in Postman](https://run.pstmn.io/button.svg)](https://god.gw.postman.com/run-collection/60993900-5a48c6de-ba6e-4e22-9f15-0bbbeb5e1551?action=collection%2Ffork&source=rip_markdown&collection-url=entityId%3D60993900-5a48c6de-ba6e-4e22-9f15-0bbbeb5e1551%26entityType%3Dcollection%26workspaceId%3D8bf4b341-2878-4e2b-8e35-98ef9a6a3bb6)

### Apps using Shelf

| App | What it is |
| --- | --- |
| [Unshelved](https://unshelved.c0up.com/) | A free reading tracker for iPhone and iPad |
| [Midoka](https://www.midoka.app/) | An anime, manga and figurine tracker for iPhone, iPad and the web |
| [Folio](https://github.com/pernambucopirate/Folio) | A free, open-source reading tracker for Android |

Does your app or website use Shelf?
[Open an issue](https://github.com/shelf-books/site/issues/new?title=New%20app)
with a link to it, so it can be listed here and on [shlf.bid/api](https://shlf.bid/api#apps).

## Agents

`/mcp` is an MCP server (streamable HTTP, no sessions, no login). Its reading tools build an
API request and run it through the API router, so they answer exactly what the API answers; `get_page`, `suggest_edits`, `edit_status` and
`upload_image` go
through the same checks, limits and review queue as the editor, without its browser check.
`/llms.txt`, `/.well-known/mcp/server-card.json` (also `/.well-known/mcp.json`),
`/.well-known/api-catalog`, `/.well-known/agent-skills/` and `/.well-known/security.txt` come
from `templates/agents/`. Every page is markdown for requests with `Accept: text/markdown` and at its
address with `.md` (`/index.md` for the start page), converted from its HTML by
`src/pages/markdown.rs`. Cloudflare keeps one answer per address whatever `Accept` says, so it
rewrites such requests to `/markdown/…`, and nginx sends only those with `Accept: text/markdown`.
`robots.txt` lets everyone in, AI included, except endless pages.

[![Add to Cursor](https://cursor.com/deeplink/mcp-install-dark.svg)](https://cursor.com/en/install-mcp?name=shelf&config=eyJ1cmwiOiJodHRwczovL3NobGYuYmlkL21jcCJ9)
[![Add to VS Code](https://img.shields.io/badge/VS_Code-Add_MCP_server-0098FF)](https://vscode.dev/redirect/mcp/install?name=shelf&config=%7B%22type%22%3A%22http%22%2C%22url%22%3A%22https%3A%2F%2Fshlf.bid%2Fmcp%22%7D)

```sh
claude mcp add --transport http shelf https://shlf.bid/mcp
```

## F-Droid repository

The proxy in front serves `/fdroid/repo/`, the F-Droid repository of the app, from the
`fdroid-repo.tar.gz` that each release of
[shelf-books/android](https://github.com/shelf-books/android) signs. Its address, QR code and
fingerprint are in `templates/app.html` and `templates/agents/llms.txt`.

## Edits

`/edit` changes books, authors and series and adds new books without an account; `/review`
is for those with the key. Changes follow `/edit.schema.json`
(`src/edits/edit.schema.json`). Without the key a change waits in a queue nobody else sees;
with the key it is on the pages at once.

| Route | Does |
| --- | --- |
| `POST /edits` | A batch, with a solved puzzle from `GET /edits/challenge` |
| `GET /edits/page` | The values a page shows now, for the editor |
| `GET /edits/history`, `GET /edits/queue` | What changed on a page, what waits (key) |
| `POST /edits/queue` | `take`, `drop`, `undo` or `revert` (key) |
| `POST /edits/image`, `GET /edits/image/{name}` | Uploads, which wait until accepted |
| `GET /i/{name}/{width}.avif` | Accepted images, kept forever |

Spam has no readers, since nothing unchecked is public. Every batch and image needs a
SHA-256 puzzle signed for one network (/24 or /48), which gets harder with use and is
trivial with the key. Requests
must come from the page itself. Networks and everyone have daily and hourly limits, and so
does the queue. Fields have fixed forms, texts hold no links or markup, and changes must
change something. Images are decoded and encoded anew. Values with a source at Wikipedia
(as it was a week ago), ISFDB or the BnF are looked up there. Tor is refused by
Cloudflare's country `T1` and the Tor Project's exit list. The proxy in front must set
`X-Visitor-Address` itself and drop the one sent by visitors.

| Setting | Default | Holds |
| --- | --- | --- |
| `EDITS_DIR` | `edits` | The log, `edits.key`, `edits.closed` and `images/` |
| `EDITS_EXPORT` | none | Where the edits are dumped for the catalogue build |
| `CLOUDFLARE_ZONE`, `CLOUDFLARE_TOKEN_FILE` | none | Purging by cache tag |

`edits.key` holds the SHA-256 of the key. Opening `/review#key=<key>` once keeps it in that
browser. While `edits.closed` exists only those with the key can send anything.

### Log

`<EDITS_DIR>/edits.log.jsonl` is only added to. It is read at start and followed every few
seconds, so two servers can share it while one replaces the other. Each line is one record
with a `type` and `added` (Unix seconds):

| `type` | Fields | Means |
| --- | --- | --- |
| `publish` | `batch`, `editor`, `edits` | Edits on the pages. An edit is known by batch and its place among all edits of that batch |
| `suggest` | `batch`, `editor`, `note`, `edits`, `checks` | Edits that wait |
| `decide` | `batch`, `places` | Suggested edits that were taken or dropped; no `places` means all |
| `undo` | `name`, `places` | Takes edits off the pages. `name` is a batch, or without `places` also an editor |
| `compact` | `batch`, `places` | Edits the catalogue now shows by itself, so they leave the overlay |

`editor` is a name for a network that changes every day. Undone and compacted edits stay in
the log. `site undo-edits <EDITS_DIR> <batch or editor>` undoes from the shell; a running
server picks it up within seconds.

Every data swap hands the new catalogue to `Edits::set_catalogue`, which compacts the edits
the catalogue already shows without them, for example a cover that the catalogue now has.

### Export

Every 5 minutes, if anything changed, the edits are dumped like the crawl: a new folder
`<EDITS_EXPORT>/.dump-<time>` with `edits.jsonl` and `manifest.json` (`format`, `release`,
`created`, `counts.edits`, and `files` with size and SHA-256), then the `current` link moves
to it and only it and the one before stay. tn1 serves `current` at
`https://dl.shlf.bid/edits/`. Each line of `edits.jsonl` is one edit on the pages, oldest
first; later lines win:

```json
{"batch":"9f2c4e1a7b3d","added":1765000000,"kind":"work","id":12,"field":"title","value":"Harbor Lights","old":"Harbour Lights","language":"en","source":"https://…"}
```

The fields are those of the schema: `kind`, `id`, `field`, `value`, and when set `old`,
`detail`, `year`, `language`, `source` and `edition` (an ISBN-13). An empty `value` removes
`old`. `cover` and `photo` name an image at `https://shlf.bid/i/<name>/<width>.avif`, widths
160, 320 and 640 for covers and 96, 192 and 384 for photos; `none` hides a wrong one. New
books have kind `new` and numbers from 1000.

### Translations

`/translate` is for the texts of the app and of this site, without an account and with the same
puzzle, limits and key as the edits. With the key the page also shows what waits. The repository
of a project stays the source of its texts. The app publishes one JSON file, listed in `PROJECTS`
(`src/edits/translations.rs`) and read every ten minutes. This site has its own in `src/texts/`, one
file per language, built into the binary.

Pages with a language in their address (`/book/27482/de`) are written in that language. All others
are English, and `static/language.js` puts in the texts of the visitor's language. Templates and
code use `texts.get("key")` and its siblings in `src/texts.rs`; a new text needs only its key in
`src/texts/en.json`, and English fills in until it is translated. Scripts look texts up by the
English text, `say('Books: %s', count)` from `static/texts.js`, and so do the field names of the
schema and the refusals of the server. `/docs`, `/review` and source lists stay English.

```json
{"texts": [{"key": "books#other", "text": "%d books", "limit": 30}], "languages": {"de": {"books#other": "%d Bücher"}}}
```

`limit` is optional, `#one`, `#few`, … are plural forms. `GET /translations/<project>/accepted`
has what was accepted and is not in the project yet; a daily
workflow of each repository, `Translations`, commits it. Texts of this site show after the next
deploy. `<EDITS_DIR>/translations.log.jsonl` is only added to: the last line
about a text says whether it is `waiting`, `taken`, `dropped` or `done`, which means in the
project.

### Many changes at once

```sh
node .github/scripts/suggest.mjs --show /b/151919/en             # what a page has now
node .github/scripts/suggest.mjs changes.json [--dry-run]        # send changes and their images
```

Sends a JSON file of changes to the review queue, without a key. A second run sends only
what is left.

### Moving from the old server

```sh
site migrate-edits <old data> <EDITS_DIR>
```

Reads `edits.jsonl` and `suggestions.jsonl` of the old server, writes the log in time
order and copies `images/`, `edits.key` and `edits.closed`. It refuses to write over an
existing log.

### Covers and purging

Covers and author photos are fetched, trimmed and encoded to AVIF on the first request,
kept on disk and served as immutable (`src/covers.rs`). The cover the catalogue chose
always wins. Covers of other editions are only asked for if it does not exist, not if
its source is down. Only the requested size is made, as hardly anybody asks for a second
one. At most two images are encoded and two decoded at once. A cover that takes longer
than 8 seconds is answered with 503 and `Retry-After`, finished in the background and
asked for once more by the page (`static/covers.js`). The covers of the 2,000 most read
books of every language are prepared ahead in all sizes, about one per second. Sizes
that would hardly differ share one file. Sources without a cover are asked again after
30 days, failing ones after 15 minutes. Each hour the site checks the disk: once less
than 17% is free, it removes the least recently requested images until 20% is. The
access time of a file is its last request, set by the site itself, so the disk should be
mounted with `noatime`. Accepted images replace those of the catalogue for an hour at
the browser and a week at Cloudflare.

`src/purge.rs` purges Cloudflare by cache tag, never everything: `shlf-catalogue` when a new
catalogue is served or the code, templates or assets that make the pages changed
(`PAGES_HASH` in `src/build.rs`; noted in `purged`, so a restart, a new crawl or any other build
purges nothing, and the sitemaps note the same in `sitemaps/written`), and `w<id>`, `a<id>`, `s<id>` and `n<id>` for books, authors, series and new books
after an edit. Pages and covers carry these tags in `Cache-Tag`.

## Contributing

Bugs and ideas go to the [issues](https://github.com/shelf-books/site/issues). How to build,
test and send changes is in [CONTRIBUTING.md](.github/CONTRIBUTING.md), how to report a
vulnerability in [SECURITY.md](.github/SECURITY.md), and what changed in
[CHANGELOG.md](.github/CHANGELOG.md).

The code is mirrored daily on [Codeberg](https://codeberg.org/shelf-books/site).
