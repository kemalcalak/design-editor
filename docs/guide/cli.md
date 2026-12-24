# Command line

`de` drives a running editor, or a headless one, over MCP:

```bash
de start --file landing.de          # open the editor on a file
de tools                            # list every MCP tool with its schema
de <tool> key=value ...             # call one tool
de export-frames --output-dir out   # export every frame on the active page
de export-frames --output-dir out --format svg   # layered SVGs for Figma
de export-deck --output deck.pptx   # export the page's boards as a deck
de start --headless --file a.de     # windowless MCP server for CI or scripts
```

`de help` lists every command.

### Long exports

`export-frames` and `export-deck` run on the server under an id. `de` waits
until the export ends, however long it takes, and prints progress after two
seconds. If it stops waiting (`--wait SECONDS`, or a server that no longer
answers) it exits 1 with "server state unknown" and the command that picks
the export up again:

```bash
de export-status exp-18f2 --output out --follow   # wait for it again
de export-status --output out                                     # the latest export into out
de export-frames --output-dir out --export-id exp-18f2            # finish an interrupted one
```

The reply and `export-status` carry a `state`:

| State | Meaning |
|---|---|
| `running` | exporting, or waiting for another export to end |
| `complete` | every file was written; `manifest` names the list of them |
| `partial` | it ended, and `failed` lists the files that could not be written |
| `failed` | it ended without a usable file |
| `interrupted` | the server stopped in the middle; the same command with `--export-id` writes the missing files, from the same document only |
| `stale` | it ended, but its files were replaced or removed since |

The exit status is 0 only for `complete`. For `partial` and `failed`, `de`
prints how many files landed on stderr and exits 1; the reply with the lists
of written and failed files is still on stdout. `export-status` without
`--follow` only reports, so it exits 0 for any state.

Running the same command with the same `--export-id` never exports twice.
The records are in `.de-export` in the output folder (next to a deck file):
one `.jsonl` (and an empty `.lock`) per export for the last 20, and a `.manifest.json` only for a
complete one. MCP clients get the same from `export_frames` and `export_deck`
(`exportId`, `wait: false`) and `get_export_status`.

## Headless design agent

`de agent` runs the in-app design agent without the app or a window: the
same prompt, tools, checks and finalize pass as the chat and the MCP
`run_design_agent` tool.
Release builds include it; a `de` built from source with
`--no-default-features` leaves it out (and is about 50 MiB smaller).

```bash
de agent -p "A pricing page with three plans" --out pricing.de
de agent -p "Add a settings screen" --in app.pen --out app.de --export png,pdf
de agent --tasks screens.yaml --parallel 3 --json > report.json
de agent --list-providers
```

- `--in` (`.de`, pen.dev `.pen` or `.pptx`) is the starting document and is
  never written; without it the agent starts from an empty document.
- `--out` (`.de`) is written only when the run succeeds, through an atomic
  save, so a failure, a timeout (`--timeout`, default 600 s) or Ctrl+C leaves
  it as it was.
- `--export png|pdf|html|svg` (repeat or comma-separate) exports after the
  save into the task's own folder, `<export root>/<task name>/` (root:
  `--export-dir`, default `<out folder>/exports`; a single prompt's task name
  is the `--out` file name): PNG and SVG one file per top-level frame, PDF one
  page per board, HTML one page with an `assets/` folder.
- A prompt may be at most 32 KiB; a longer one stops the run before it
  starts.

### Providers

The first match wins; keys are never read from the command line or printed.

1. A provider name (`--provider`, a task's `provider`, or `DE_AGENT_PROVIDER`)
   picks a provider saved in the app (Settings > Agents) by id, display name
   or preset.
2. An API key in `DE_AGENT_API_KEY` (or the variable `--api-key-env NAME`
   names; give it the variable's name, never the key) runs an unsaved
   provider, for CI: `--api-format anthropic|openai`
   (`DE_AGENT_API_FORMAT`, default `anthropic`), `--base-url`
   (`DE_AGENT_BASE_URL`, default the format's public endpoint) and a model,
   which is required.
3. Otherwise the first ready provider saved in the app.

`--model` (or `DE_AGENT_MODEL`) picks the model; a saved provider only runs
the models saved on it, by default its first. Saved providers are read from
`--settings`, `DE_AGENT_SETTINGS`, or the app's own settings file.

### Tasks file

```yaml
defaults:              # optional, every task inherits these
  export: [png]
  exportDir: shots     # export root: each task writes into shots/<name>/
  model: claude-sonnet-4-5
  timeout: 900
tasks:
  - name: landing      # optional, defaults to the out file's name
    prompt: A landing page for a coffee roaster
    out: out/landing.de
  - prompt: The same roaster's shop page
    in: out/landing.de
    out: out/shop.de
    export: [png, pdf]
```

JSON works too. Relative paths resolve against the file's folder and
unknown keys are errors. A task's own value beats the command-line flags,
which beat the file's `defaults`, so a CI job can override a checked-in file
without editing it. Before anything runs, every task is checked: names must
be folder names and unique ignoring case, no two tasks may write the same
`out` (compared after resolving `.` / `..`, and ignoring case on macOS and
Windows), and no two export folders may overlap or fall on a document or its
asset folder.

`--parallel N` runs up to N tasks at once (at most 16). They share one
request pacer: provider requests start at least 350 ms apart
(`DESIGN_EDITOR_BUILTIN_HTTP_MIN_GAP_MS`), and every 429 widens that gap for
all tasks. Tasks start in their listed order, so with `--parallel 1` (the
default) a task can start from an earlier task's `out`.

### Output and exit status

Progress goes to stderr (`--quiet` silences it). Stdout gets a summary, or
with `--json` a report: each task's status, files, exports, duration, tool
calls, token use (`null` when the provider does not report it) and the stage
and message of a failure, plus totals. A task is `ok`, `failed`,
`cancelled` (stopped before its `out` was written) or `interrupted` (saved,
then stopped by Ctrl+C before its exports). The exit status is 0 when every
task succeeded (the report's `ok`), 1 when one failed, 2 for bad arguments,
a bad tasks file or provider setup (nothing ran) and 130 when Ctrl+C cut a
task short (a second Ctrl+C exits at once).

