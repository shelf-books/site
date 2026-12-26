# Security Policy

## Supported versions

The version that runs at [shlf.bid](https://shlf.bid), built from the latest `main`.

## Reporting a vulnerability

Report privately through
[GitHub Security Advisories](https://github.com/shelf-books/site/security/advisories/new).
Please do not open a public issue. If you have no GitHub account, write to the contact in
[security.txt](https://shlf.bid/.well-known/security.txt).

Include the address or commit, steps to reproduce and the impact you see. Expect a first
reply within seven days and a fix or a plan before any public disclosure. Please do not
load-test shlf.bid or send test edits to it; run the site yourself instead, see
[CONTRIBUTING.md](CONTRIBUTING.md#setup).

## Scope

Relevant reports: changing pages without the review key, reading suggestions or uploads that
wait for review, running scripts on the pages, reading or writing other files on the server,
making the server send requests it should not, and stopping it with few requests.

Wrong book data is not a security problem: [correct it](https://shlf.bid/edit) instead.

## What you can expect

- Reading needs no account and no key.
- Nothing a visitor sends is public before someone with the review key accepts it.
- The edits log holds no IP address, only a name for your network that changes every day.
- Everything on the pages is public. The site has no user accounts and no passwords.

## How the site is protected

Everything that comes from outside is untrusted:

| From outside | What could go wrong | Protection |
|---|---|---|
| Edits and translations | Spam, links, markup, scripts | Fixed forms for every field, no links or markup in texts, a review by a person, and templates that escape what they show |
| Uploaded images and covers of other sites | Crafted files crash the server or fill its memory | Limits on file size and decoded size, decoders written in Rust, few images at once, and every image is encoded anew. Fuzzed on every change |
| Many requests | Overload, a full review queue or disk | A SHA-256 puzzle for each batch, limits per network and for everyone, limits on body size and on the queue, and old covers are removed |
| Sources named in edits | Requests to internal servers | Only Wikipedia, ISFDB and the BnF are read, over HTTPS and without redirects |
| Names in addresses | Reading other files | Only names of the expected form reach the disk |
| Requests from other websites | Edits in the name of a visitor | The editor takes them only from shlf.bid itself, and pages cannot be framed. Agents use `/mcp`, where the same checks, limits and review apply |

Only the SHA-256 of the review key is on the server. The code is Rust without
`unsafe` blocks. CodeQL and Semgrep check every change, and Dependabot reports vulnerable
dependencies.

## Verify what you run

There are no binaries to download. Commits on `main` are signed, `Cargo.lock` fixes the
version and checksum of every library, and the two from our own repositories are fixed to a
commit:

```sh
git verify-commit HEAD
cargo build --release --locked
```

GitHub also shows the signature of
[every commit](https://github.com/shelf-books/site/commits/main).

## Known limits

- The site trusts the proxy in front of it. That proxy must set `X-Visitor-Address` itself
  and drop the one sent by visitors, or the limits per network do not hold.
- The browser of a reviewer keeps the review key in its local storage.
- `paste`, a build-time macro used by the AVIF encoder, is
  [no longer maintained](https://rustsec.org/advisories/RUSTSEC-2024-0436). It has no known
  vulnerability and no fixed version.
