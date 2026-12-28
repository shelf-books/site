# Contributing

Bug reports, corrections, translations, ideas and code are all welcome.

| You want to | Go to |
|---|---|
| Report a bug or share an idea | [Issues](https://github.com/shelf-books/site/issues) |
| Report a security problem | [SECURITY.md](SECURITY.md) |
| Correct a book | [shlf.bid/edit](https://shlf.bid/edit), no account needed |
| Translate the site | [shlf.bid/translate](https://shlf.bid/translate), no account needed |
| Change the code | [Setup](#setup), then [Workflow](#workflow) |

New here? Correcting a book or translating some texts needs no knowledge of the code. Or
pick an issue marked
[good first issue](https://github.com/shelf-books/site/labels/good%20first%20issue).

## Who decides

[tn3w](https://github.com/tn3w) maintains the site alone: reviews and merges changes, runs
the server, holds the review key and answers security reports. Decisions are made in the
open, in issues and pull requests, and anyone can argue for a different one there.
Contributors write code, report bugs and translate; that needs no special access. Everyone
follows the [Code of Conduct](CODE_OF_CONDUCT.md).

## Setup

You need the current stable [Rust](https://rustup.rs) and `nasm`, which the AVIF encoder is
built with.

This runs the site at <http://127.0.0.1:8007> with the small catalogue of the tests. What it
stores goes to `target/data`:

```sh
mkdir -p target/data
CATALOGUE="$PWD/tests/catalogue-2026-11-05" cargo run -- target/data 127.0.0.1:8007
```

The settings are in the [README](../README.md#run).

## Code map

| Path | Holds |
|---|---|
| `src/data.rs`, `src/catalogue.rs` | Loading the catalogue and the crawl, and swapping in new ones |
| `reader/` | What is known about a book, author or series, from the catalogue, the crawl and edits. Pages, API and Shelf for desktop share it |
| `src/pages/`, `templates/` | The pages, also as markdown |
| `src/api.rs`, `src/openapi.json` | The API and its description |
| `src/mcp.rs`, `templates/agents/` | The MCP server and files for agents |
| `src/edits/` | Edits, translations, their checks, limits and log |
| `src/covers.rs` | Fetching, checking and encoding images |
| `static/` | Scripts, styles and pictures |
| `src/texts/`, `src/names/` | Texts of the site and names of countries, languages and so on |
| `tests/fuzz/` | Fuzzing of images and edits |
| `.github/scripts/` | Sending many edits at once and fetching accepted translations |

## Workflow

1. For a large feature, open an issue first so we can agree on it.
2. Fork and branch off `main`. One topic per pull request.
3. Make the change. Every bug fix and every major new feature needs automated tests.
4. Run the checks. Warnings fail them:

   ```sh
   cargo fmt --check
   cargo clippy --locked --workspace --all-targets -- -D warnings
   cargo test --locked -p site -p reader
   ```

   For a single test: `cargo test --locked <part of its name>`

5. Update the README if behaviour changed, and [CHANGELOG.md](CHANGELOG.md) if visitors
   or users of the API notice it.
6. Open the pull request. Say what changed and how you tested it, with light and dark
   screenshots if it is visible.

If you change how images or edits are read, fuzz them too, with
[cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) and nightly Rust:

```sh
mkdir -p tests/fuzz/corpus/edit
cargo +nightly fuzz run --fuzz-dir tests/fuzz --dev edit \
  tests/fuzz/corpus/edit tests/fuzz/seeds/edit
```

### Review

Pull requests from contributors are read line by line before they are merged. A change is
accepted when:

- it fits the site, covers one topic and is no larger than needed
- it handles errors and edge cases, and trusts nothing that comes from outside
- it keeps the API compatible, as the [terms](https://shlf.bid/terms#promise) promise
- new dependencies, requests and workflow changes have a reason
- its tests fail without the change and pass with it
- all checks on GitHub pass

## Style

- `rustfmt` formats the code and Clippy checks it.
- Follow the surrounding code. Less code beats more code.
- Self-documenting names, early returns, shallow nesting, at most 90 characters per line.
- No comments that repeat the code.
- Every source file starts with the copyright and license lines the others have.
- Tests use invented books and authors, or the small catalogue in `tests/`.

## Translations

A person checks every text sent on [shlf.bid/translate](https://shlf.bid/translate), then
the `Translations` workflow commits it within a day. Don't edit other languages in `src/texts/`
by hand. Add new texts to `src/texts/en.json`; they show up for translation by themselves.

## License

The site is under the [MIT license](../LICENSE), and so is what you contribute.
