# Desktop and CLI offline Help

The canonical user-facing content is `docs/desktop/USER_GUIDE.md` and
`docs/desktop/USER_GUIDE.zh-TW.md` for Desktop, and
`docs/cli/USER_GUIDE.md` and `docs/cli/USER_GUIDE.zh-TW.md` for CLI. `template.html` and `help.css` in this
directory are presentation sources for the page layout and styling.
Help includes neither engineering documentation nor Search.

`scripts/generate_help.py` renders those sources into
`apps/desktop/public/help/desktop.html`, `desktop.zh-TW.html`, and `help.css`.
It also renders CLI sources into tracked `crates/serial-tool-cli/help/cli.html`,
`cli.zh-TW.html`, and `help.css`.
These generated runtime files are tracked in Git. Do not edit them directly.
Regenerate after changing either guide, the template, or the stylesheet.

| Source | Generated file |
| --- | --- |
| `docs/desktop/USER_GUIDE.md` | `apps/desktop/public/help/desktop.html` |
| `docs/desktop/USER_GUIDE.zh-TW.md` | `apps/desktop/public/help/desktop.zh-TW.html` |
| `docs/cli/USER_GUIDE.md` | `crates/serial-tool-cli/help/cli.html` |
| `docs/cli/USER_GUIDE.zh-TW.md` | `crates/serial-tool-cli/help/cli.zh-TW.html` |
| `docs/help/template.html`, `docs/help/help.css` | Both bundles; `help.css` in each bundle |

Run the following commands from the repository root.

On Windows PowerShell, a virtual environment is recommended but optional.
Create it and install the pinned Help dependency once:

```powershell
python -m venv .venv
.\.venv\Scripts\python.exe -m pip install -r scripts/requirements-help.txt
```

Use its Python executable directly to generate and validate Help; activating
the virtual environment in PowerShell is not required:

```powershell
.\.venv\Scripts\python.exe scripts/generate_help.py
.\.venv\Scripts\python.exe -B scripts/test_generate_help.py
.\.venv\Scripts\python.exe scripts/generate_help.py --check
```

Developers with a suitable existing Python environment can use the original
commands:

```sh
python -m pip install -r scripts/requirements-help.txt
python scripts/generate_help.py
python -B scripts/test_generate_help.py
python scripts/generate_help.py --check
```

The sync check generates into a temporary directory and compares the regenerated output with the tracked Desktop and CLI Help bundles. It also validates:

- locale tags;
- absence of an in-page language selector;
- template expansion;
- the link policy below.

Only HTTPS public URLs (with a host name) and links to Help pages in the same bundle (without a query or fragment) are retained. Local Markdown links, in-page anchors, HTTP and `mailto:` links, and other relative or unsupported link forms are rejected, not rewritten.

To inspect the generated output without changing the tracked bundles, generate
the complete Desktop and CLI Help bundles into a staging directory instead:

```powershell
.\.venv\Scripts\python.exe scripts/generate_help.py --output-dir .tmp_tests/generated_help
```

```sh
python scripts/generate_help.py --output-dir .tmp_tests/generated_help
```

`--output-dir` and `--check` are mutually exclusive.

Python and Markdown are used only for Help development and CI validation.
Normal CLI/Desktop builds and the Windows EXEs do not require Python. Vite and Tauri
builds consume the tracked bundle without running the generator. Vite copies
it to `dist/help/`; Tauri serves it as application assets in an on-demand
internal Help window.

Desktop selects the bundled Help page from its current locale and passes its
theme preference in the Help URL. Help has no separate language selector,
persistent theme setting, or live connection to the main window. Selecting Help
again updates an existing window when the Desktop locale or theme changes;
otherwise it focuses the window without reloading the current chapter.

The CLI executable embeds the tracked CLI HTML/CSS using Rust `include_bytes!`.
`serial-tool user-guide [--lang en|zh-TW]` (default language: English)
extracts a content-identified bundle under
`%LOCALAPPDATA%/Serial Tool/help/cli/<fingerprint>/` on Windows. On
non-Windows systems it uses `$XDG_CACHE_HOME/Serial Tool/help/cli/<fingerprint>/`,
or `~/.cache/Serial Tool/help/cli/<fingerprint>/` when `XDG_CACHE_HOME` is
unset. It then opens the bundle in the system default browser. Cached
files are reused or repaired as needed; no HTTP server or adjacent HTML sidecars are distributed.
