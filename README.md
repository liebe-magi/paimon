# P.A.I.M.O.N

**English** | [日本語](README.ja.md)

![P.A.I.M.O.N — Personal Agent Interface for Memory Organization and Navigation](docs/assets/banner.jpg)

**Personal Agent Interface for Memory Organization and Navigation**

P.A.I.M.O.N (Paimon) is a local Rust CLI for managing **agent profiles, startup instructions, working memory, and recall indexes** so you can continue working with the *same agent* even when you switch models or clients (Codex, Claude Code, Antigravity, T3 Code, etc.).

> **Status**: v0.1.0. Provides the local CLI, generic profile templates, and bundled Skills (`paimon` and `paimon-dreaming`). Dual-licensed under `MIT OR Apache-2.0`.
>
> **Language note**: Design documents (`docs/`), bundled Skills, and generated instruction templates are currently written in Japanese. Modern LLMs handle them directly; English localization is left for future work.

---

## Why P.A.I.M.O.N?

Switching between AI coding clients and models causes recurring friction:

- Agent persona and rule files (`CLAUDE.md`, `AGENTS.md`, `GEMINI.md`, etc.) drift apart across clients.
- Ongoing tasks lose their progress, open decisions, and next steps across sessions.
- User-level long-term facts get tangled with agent-specific behavior and task state.

Paimon keeps an agent's identity, rules, working notes, and memory index inside **one standalone profile directory**, and generates a single shared instruction file that every client can point to.

---

## Relationship with Irminsul

Paimon is designed as a companion to [**Irminsul**](https://github.com/liebe-magi/irminsul), the user-level long-term memory and Wiki server:

```text
Client A ─┐
          ├─ Selected profile ── Persona, rules, working memory, recall index
Client B ─┘    (P.A.I.M.O.N)
    │
    └─ MCP / remote CLI ── Personal Irminsul ── Long-term memory, history & grounded Wiki
                       (Irminsul)
```

| Repository | Scope | Responsibility | Standalone use |
|---|---|---|---|
| **P.A.I.M.O.N** (this repo) | Per agent | Persona, behavioral rules, working memory handoff, startup memory index (Layer 4) | Yes (profile & task handoff) |
| [**Irminsul**](https://github.com/liebe-magi/irminsul) | Per user | Source-backed facts, events, decisions, revision history, grounded Wiki (Layers 1–3) | **Yes** |

Save an entity UUID for current status, a page UUID for a guide, or a section UUID for a particular explanation. Keep a record UUID for the original claim. Legacy topic names still work.

For example, when planning a trip: **Paimon** hands off *"next step: decide camera gear; check Irminsul topic `camera-a` for gear ownership"*, while **Irminsul** provides the up-to-date, cited fact of whether you still own that camera — even if another agent recorded a sale yesterday.

---

## Key Features

- **One directory = one profile**: Lives in any private directory you choose; no required parent path or Git repository.
- **Shared `AGENTS.md` generation & staleness detection**: `paimon build` generates a unified instruction file for multiple clients while referencing `USER.md` and `MEMORY.md` by absolute path (so updating your memory index does not require rebuilding). Verify freshness with `--check`.
- **Optimistically locked working memory (`working`)**: Persist compact progress summaries, open decisions, and next steps per task with revision checks instead of carrying full chat transcripts.
- **Dreaming lock & post-forget audit (`audit`)**: Provides a cooperative TTL lock for agent reflection and an NFKC-normalized scanner (`audit`) to check profile files and generated instructions for selected terms after `irminsul forget`.
- **Bundled Skills with drift detection**: Ships both the [general Skill](.agents/skills/paimon/SKILL.md) and [Dreaming Skill](.agents/skills/paimon-dreaming/SKILL.md) inside the binary, verifiable via `paimon skill check`.

---

## Profile Layout

Created by `paimon init <path>`:

| Relative path | Role | Primary updater |
|---|---|---|
| `paimon.toml` | Profile settings such as the Irminsul transport and MCP server name (no credentials) | User |
| `IDENTITY.md` | Agent name, role, and self-identification | User |
| `SOUL.md` | Values, communication style, and relationship with the user | User (proposals require consent) |
| `AGENTS.md` | Workflow rules, approval boundaries, and memory hygiene | User |
| `USER.md` | How to address the user and baseline context | User |
| `MEMORY.md` | Compact index read at the start of every session (triggers & pointers) | Agent (proactively updated) |
| `memory/index/` | Detailed per-topic lookup pointers | Agent |
| `memory/working/` | In-progress task handoff notes (status, open items, next step) | Agent |
| `dreaming/reports/`, `proposals/` | Reflection logs and proposed rule/persona edits for user review | Dreaming agent |
| `skills/` | Profile-specific Skills | User |

---

## Quick Start

Requires macOS or Linux with Rust / `cargo` (or Nix Flakes + `direnv`). No Irminsul server or client configuration is needed to try a fictional profile. Examples below use standard POSIX shell (`bash` / `zsh`).

```bash
cargo build --locked

work="$(mktemp -d)"
agent="$work/guide"
target/debug/paimon init "$agent"
target/debug/paimon --dir "$agent" check
target/debug/paimon --dir "$agent" context
```

Edit `$agent/IDENTITY.md` with a fictional persona and add a pointer to `$agent/MEMORY.md` (for example: *"For camera gear questions, check Irminsul topic `camera-a`"*), then re-run `context` to inspect the assembled Markdown context. Be careful where you share `context` output once real profile data is added.

---

## Detailed Usage

### Common CLI Commands

Omit `--dir` to operate on the current working directory.

| Command | Behavior |
|---|---|
| `paimon init <path>` | Initialize a new or empty directory as a profile (aborts if files already exist) |
| `paimon [--dir <path>] check [--output <file>]` | Validate `paimon.toml`, the 5 core Markdown files, required directories, and optional generated `AGENTS.md` freshness |
| `paimon [--dir <path>] build [--output <file>] [--check]` | Generate the shared startup instructions (`AGENTS.md`); `--check` verifies freshness without writing |
| `paimon [--dir <path>] context [--working <name>]` | Output the base context plus one optional working note (does not connect to Irminsul) |
| `paimon [--dir <path>] working list` | List working note names, one per line |
| `paimon [--dir <path>] working show <name> [--with-revision]` | Print a working note (optionally prefixed with its revision line) |
| `paimon [--dir <path>] working save <name> [--if-match <rev>]` | Create or update a working note from stdin (updates require the read revision) |
| `paimon [--dir <path>] working remove <name> --if-match <rev>` | Delete a completed working note only if its revision matches |
| `paimon [--dir <path>] dreaming lock [--ttl <s>]` / `renew <token>` / `unlock <token \| --force>` | Acquire, extend, or release the cooperative Dreaming lock (60–604800s, default 1800s) |
| `paimon [--dir <path>] audit [--forget-preview] [<term>...] [--output <file>]` | Scan the profile and optional generated file (NFKC + lowercase) for lingering terms after `irminsul forget` without echoing content or search terms |
| `paimon skill show [paimon \| dreaming] [--with-revision]` | Print the bundled Skill (optionally prefixed with SHA-256) |
| `paimon skill check <file> [paimon \| dreaming]` | Check whether a local Skill file matches the version bundled in the binary |

### Generating and Updating Shared `AGENTS.md`

```bash
target/debug/paimon --dir "$agent" build
target/debug/paimon --dir "$agent" build --output "$work/AGENTS.md"
```

- **How it works**: Embeds `IDENTITY.md`, `SOUL.md`, `AGENTS.md`, and startup instructions to read `MEMORY.md` before every first response. Because `USER.md` and `MEMORY.md` are referenced by absolute path, updating your index never requires rebuilding.
- **Deployment**: Save the generated file in a private directory outside the profile and symlink each client's global instruction path (`~/.codex/AGENTS.md`, `~/.claude/CLAUDE.md`, `~/.gemini/GEMINI.md`, etc.) to it. The CLI never mutates client configs directly.
- **Staleness checks & safety**: Re-run `build --output` whenever `IDENTITY.md`, `SOUL.md`, `AGENTS.md`, or `paimon.toml` changes, or verify with `build --output <file> --check` / `check --output <file>`. Hand-written files, manually edited outputs, outputs from another profile, and symlinks are refused rather than overwritten.

### Handing Off Working Memory (`working`)

Task names omit `.md`:

```bash
printf '%s\n' '# Trip Prep' '- Done: Compared itineraries.' \
    '- Open: Camera gear to pack.' '- Next: Check camera-a in Irminsul.' \
    | target/debug/paimon --dir "$agent" working save trip
target/debug/paimon --dir "$agent" working list
target/debug/paimon --dir "$agent" context --working trip
```

Pass the read revision via `--if-match` when updating:

```bash
snapshot="$(target/debug/paimon --dir "$agent" working show trip --with-revision)"
rev="$(printf '%s\n' "$snapshot" | head -n 1)"
printf '%s\n' "$snapshot" | tail -n +2
printf '%s\n' '# Trip Prep' '- Done: Compared itineraries and gear weight.' \
    '- Open: Camera gear to pack.' '- Next: Check camera-a in Irminsul.' \
    | target/debug/paimon --dir "$agent" working save trip --if-match "$rev"
```

### Using Bundled Skills in Clients

With this repository open as your workspace, invoke the Skill to resume a profile task:

```bash
request="CLI: $PWD/target/debug/paimon. Resume task 'trip' for profile '$agent' and tell me the open items and next step. Do not save this time."
printf '$paimon %s\n/paimon %s\n' "$request" "$request"
```

- Use `$paimon` in [Codex](https://developers.openai.com/codex/skills/) or `/paimon` in [Antigravity](https://antigravity.google/docs/skills/).
- Where MCP is unavailable, set `transport = "remote"` under `[irminsul]` in `paimon.toml` to connect through the `irminsul remote` CLI ([setup](docs/runtime.md#mcp-を使えない環境), Japanese).
- To use Paimon in another project, copy [`.agents/skills/paimon/SKILL.md`](.agents/skills/paimon/SKILL.md) (and optionally [`paimon-dreaming`](.agents/skills/paimon-dreaming/SKILL.md)) into that project's `.agents/skills/` directory, and verify against the binary with `paimon skill check <path>/SKILL.md` (append `dreaming` for the Dreaming Skill).

### Coexistence and Isolation with Client Native Memory

> **Important**: Switching Paimon profiles cannot automatically isolate or disable a client's own native memory or chat history (Codex, Antigravity, T3 Code, etc.).
>
> - When strict isolation between profiles or sessions matters, **start a fresh conversation** and **disable client-side native memory by default** (keeping native memory enabled remains an exception with residual leakage risk during client prompt assembly).
> - If native memory surfaces older clues, prioritize **Irminsul's current records and citations** for facts/decisions and **the selected Paimon profile** for persona/rules.
> - See the [Client Setup & Isolation Checklist](docs/runtime.md#クライアント別の導入・分離チェックリスト) (Japanese) for per-client steps.

---

## Design Docs (Japanese)

1. [Architecture Overview (`docs/DESIGN.md`)](docs/DESIGN.md) — Persona, rules, private data layout, and update ownership
2. [Memory & Reflection (`docs/memory.md`)](docs/memory.md) — Recall triggers, working memory handoff, Dreaming, and post-forget audit
3. [Runtime & Verification (`docs/runtime.md`)](docs/runtime.md) — Setup, migration, client isolation checklist, and integration test results

---

## Development & Testing

Push development changes to `develop`. Review and test batches in a pull request from `develop` to `main` before merging.

Unit and CLI tests create fictional profiles inside temporary directories:

```bash
# With Nix Flakes + direnv (or run cargo directly)
direnv allow .
direnv exec . cargo test --locked
direnv exec . cargo fmt --check
direnv exec . cargo clippy --locked --all-targets -- -D warnings
```

After moving a profile, use `build --output <file> --previous-profile <old-absolute-path>` to update its unedited generated instructions. See the [runtime guide](docs/runtime.md) for auditing with a pre-forget preview.

### Integration Tests with Irminsul

GitHub Actions runs the full suite against an Irminsul commit pinned in the workflow.

If **Irminsul with Phase 5 lookup support (schema v9 or later)** is checked out beside this repository, run the ignored integration suite from the Paimon root:

```bash
cargo build --locked --manifest-path ../irminsul/Cargo.toml --target-dir "$PWD/target/irminsul-test" && \
  IRMINSUL_BIN="$PWD/target/irminsul-test/debug/irminsul" cargo test --locked --test irminsul -- --ignored
```

If you already have a built binary, pass its absolute path via `IRMINSUL_BIN` in the second line. [`tests/irminsul.rs`](tests/irminsul.rs) spins up fresh temporary Irminsul workspaces to verify concurrent stdio writes, sales & color corrections, point-in-time observations vs. ongoing states, topic and entity renames, page splits, moved sections, and `forget` + `audit` end to end (see [Integration Test Results](docs/runtime.md#結合試験の結果), Japanese).

---

## Repository Scope

This repository contains design documents, source code, generic templates, and fictional test data only. Real personas, memories, conversations, client configs, and credentials are never stored here.

## License

Licensed under either of:

- [MIT License](LICENSE-MIT)
- [Apache License, Version 2.0](LICENSE-APACHE)

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this repository shall be dual-licensed as above (`MIT OR Apache-2.0`), without any additional terms or conditions.
