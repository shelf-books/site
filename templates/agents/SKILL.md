---
name: book-lookup
description: Find books, authors and series, and their ISBNs, editions, reading order, descriptions and similar books, in 33 languages. Use when a task involves a book title, an author, an ISBN, a series or a reading list.
---

# Book lookup

Use the free API at https://shlf.bid. It needs no key. With MCP, use the tools of
https://shlf.bid/mcp instead.

| Question | Request |
| --- | --- |
| Which book is meant | `GET /api/v1/search?q={words}`, optional `language=de` |
| Everything about a book | `GET /api/v1/works/{id}` |
| The book with an ISBN | `GET /api/v1/isbn/{isbn}` |
| The cover of the book with an ISBN | `GET /api/v1/isbn/{isbn}/cover`, optional `width=640` |
| Whether ISBNs are valid, and their other form | `GET /api/v1/isbn?isbns={isbn},{isbn}` |
| The book with an id of another site | `GET /api/v1/works?record=ol:OL893414W` |
| All editions, page by page | `GET /api/v1/works/{id}/editions`, optional `language=de` |
| Books like this one | `GET /api/v1/recommend?ids={id}`, up to 10 ids |
| Any good book | `GET /api/v1/search?sort=random&limit=1`, optional `tag=fantasy` |
| Every book of a language | `GET /api/v1/search?language=de`, on with `cursor={next}` |
| An author | `GET /api/v1/authors?q={name}`, then `GET /api/v1/authors/{id}` |
| All books of an author | `GET /api/v1/authors/{id}/works` |
| A series in reading order | `GET /api/v1/series?q={name}`, then `GET /api/v1/series/{id}` |
| What book websites state | `GET /api/v1/facts/work/{id}`, optional `site=goodreads` |
| The entry of a site's id | `GET /api/v1/facts?site=goodreads&id={site id}`, optional `kind=work` |
| What readers corrected since | `GET /api/v1/changes?since={unix seconds}` |
| Entries whose facts look wrong | `GET /api/v1/facts/suspects`, optional `check=birth_dates` |

## Improving the catalogue

With MCP, read a page with `get_page`, then send changes with `suggest_edits`, each with a
`source` address. `catalogue_info` with about `editing` lists the fields and rules. Edits
that fail come back by index with the current value; the rest wait for review, and
`edit_status` shows what became of a batch. Covers and photos go up with `upload_image` first.

## Reading the answer

- A whole book can have 50 KB. `fields=title,year,authors.name` answers only with those
  fields. In every list they are the fields of each of its `results`. For a single ISBN name
  the way from the top: `book.title`.
- An error says which values are allowed. Unknown parameters are ignored.
- Ids are stable. A moved id answers with a redirect to the current one; follow it.
- A book is one work in every language. `language` picks the titles and descriptions shown.
- A field that is left out is unknown. Do not present it as "none".
- `year` is the first publication. Editions have their own years, publishers and ISBNs.
- Covers: `https://shlf.bid/book/{id}/{language}/{width}.avif`, widths 160, 320 and 640.
- Link a book as `https://shlf.bid/book/{id}`, an author as `https://shlf.bid/author/{id}`.

## Limits

1,000 requests in 10 seconds, then status 429 for 10 seconds. For whole lists download the
catalogue from https://dl.shlf.bid/ and use it offline.

If requests fail, https://status.shlf.bid/api/status says whether the service is down.

Full schema: https://shlf.bid/openapi.json
