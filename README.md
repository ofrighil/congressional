# congressional

A client for the [Congress.gov API](https://api.congress.gov/) (v3) that keeps a local SQLite cache and renders a PDF report for any member of Congress. Once the cache is filled, it works offline. Linux only.

It ships as a command-line tool, a Python package, and a set of Rust crates:

| Package | What it is |
|---|---|
| `congressional-cli` | the `congressional` command |
| `congressional` (PyPI) | Python bindings (CPython 3.14+) |
| `congressional-core` | sans-IO core: typed endpoints, wire types, pagination, retry, pacing |
| `congressional` (crates.io) | blocking HTTP client and domain model |
| `congressional-cache` | SQLite cache and offline mode |
| `congressional-report` | PDF reports, rendered with Typst |

## API key

Get a free key at <https://api.congress.gov/sign-up/> and set `CONGRESS_API_KEY` (the command also reads it from a `.env` file in the current directory). `--offline` never reads it.

## Command line

```sh
cargo install congressional-cli

congressional refresh members         # fetch the current member list
congressional members senate
congressional search chuy garcia
congressional report G000586          # writes G000586.pdf
congressional --offline report G000586
```

The cache lives at `$CONGRESSIONAL_DATA_DIR/congressional.db`, else `$XDG_DATA_HOME/congressional/congressional.db`, else `~/.local/share/congressional/congressional.db`; `--db` picks another file.

## Python

```sh
pip install congressional
```

```python
import congressional

client = congressional.Client()           # api_key=..., else CONGRESS_API_KEY
client.refresh_members()
for member in client.search("chuy garcia").value:
    print(member.id, member.name)
pdf = client.report("G000586")            # bytes
```

`congressional.Client(offline=True)` answers from the cache alone.

## Versioning

All packages share one version and follow SemVer; before 1.0 a breaking change bumps the minor version. See [CHANGELOG.md](CHANGELOG.md).

## License

MIT
