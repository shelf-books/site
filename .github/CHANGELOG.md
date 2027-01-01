# Changelog

What changed for visitors of [shlf.bid](https://shlf.bid) and users of its API. The site has
no version numbers: `main` is what runs, so changes are listed by day. Changes that break
programs are announced in the [terms](https://shlf.bid/terms#promise) 90 days before.

## 2027-01-01

- Sending changes is faster: the check of the browser uses several processor cores, and
  sources are looked up at the same time, for at most 5 seconds.
- "Your suggestions" on a page no longer lists changes that were decided, also those to
  editions and those the reviewer reworded or rejected.
- The review page shows what was just accepted, and decided changes leave it.

## 2026-12-31

- Editions show the page counts of the catalogue, from its next release on. Before, only
  those that book websites state.
- Books without a page count of their own show the usual one of their printed editions, on
  their page, for search engines and as `pages` in the API.
- The API description no longer says that every Open Library id works: `record` finds the
  works and authors the catalogue lists.

## 2026-12-30

- Influences named only by a surname link to the person meant: `Nietzsche` on the page of
  Sigmund Freud led to an unknown author of one Arabic book.
- The start page credits the new sources of the next catalogue: the libraries of Piedmont and
  of Montreal, the books printed in Hong Kong, Crossref and Melinda, the union catalogue of
  Finland.
- The API page lists apps that use Shelf: [Unshelved](https://unshelved.c0up.com/),
  [Midoka](https://www.midoka.app/) and [Folio](https://github.com/pernambucopirate/Folio).
- `/api/v1/isbn/{isbn}/cover` redirects to the cover of the book with an ISBN, in the widths
  160, 320 and 640.

## 2026-12-29

- The terms name an uptime goal of 99.9%, before 99%.

## 2026-12-28

- "You might also like" and `/api/v1/recommend` find books by what few books share instead of
  repeating the most read ones, start a series at its first book, and say why each fits: the
  API in the new field `reason`, the pages by the shared subjects.
- The start page credits two new sources of the next catalogue: the publications of the
  Catalan government and the Latvian union catalogue.

## 2026-12-26

- The start page credits the new sources of the catalogue, with links and licences as in the
  app.
- The API page asks to credit all sources instead of naming only some of them.
- Search suggestions are no longer hidden behind other parts of the page.
- Security: after a change to a series, the editor links only to pages of this site.
- Security: every change is checked by CodeQL and Semgrep, uploaded images and edits are
  fuzzed, and there is a [security policy](SECURITY.md).

## 2026-12-25

- All pages have a new design with drawn objects, and every subject has its own drawing.
- The sections of the start page have pages of their own, and lists load more books while
  scrolling.
- Occupations, countries, languages, places, forms, roles and award results are translated.
- `/api` is a guide with all fields and checked examples, and `/docs` has a dark theme.
- Every page is also markdown: add `.md` to its address.

## 2026-12-24

- API: one name per thing, one route per question and documented errors. New are editions,
  changes and lookups by ids of other websites.
- API: filter by several tags at once and leave tags out.
- Books added by readers have ids that fit in a signed 32-bit integer.
- Dates have one form, and editions older than their book are gone.

## 2026-12-23

- The API shows the themes of books and filters by them.
- Search shows the edition whose title was searched, not a translation of it.
- The app page has a new design.

## 2026-12-22

- Search finds books by ISBN, treats ß like ss and puts the volumes of a series first.
- The API refuses unknown fields instead of ignoring them.
- Covers load faster, in smaller files, and every size comes from the same picture.
- The terms promise 90 days notice before breaking changes and name an uptime goal of 99%.

## 2026-12-21

- There are a privacy policy and terms of use.
- The MCP server is in the official registry and can be installed with one click.
- Random books and those of the start page open in the language of the visitor.

## 2026-12-20

- The start page is about the catalogue. The app moved to
  [app.shlf.bid](https://app.shlf.bid).
- API: look up 100 books or ISBNs at once.
- Book pages show prices in one form, name bookstores and list editions only websites know.

## 2026-12-19

- Pages are translated, and anyone can translate the site and the app at
  [/translate](https://shlf.bid/translate).
- Every subject has a page in every language.

## 2026-12-18

- Book pages show where each value comes from.
- API: `/api/v1/facts/suspects` lists entries whose facts look wrong.
- Edits sent by agents are checked one by one, and refusals name the current value.

## 2026-12-17

- First version: pages of books, authors and series, the API, the MCP server, covers and the
  public editor with its review queue.
