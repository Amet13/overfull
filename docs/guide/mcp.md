---
title: Using Overfull over MCP
description: Run overfull mcp as a Model Context Protocol server so an AI tool without a shell can check, cite, explain, render pages and diagnose a LaTeX project, with the same results and safety rules as the command line.
order: 11
section: With an agent
---

```sh
overfull mcp
```

`overfull mcp` runs Overfull as a [Model Context Protocol](https://modelcontextprotocol.io/)
(MCP) server over standard input and output. Use it when the agent cannot run a
shell command: a desktop chat app, a cloud editor, or any client that can start an
MCP server but not a terminal. If the agent has a shell, use the commands
directly (see [Working with an agent](./with-an-agent.md)); they do the same and
need no configuration.

You do not start the server yourself. The MCP client starts it and talks to it.

## Configure a client

Most clients take a JSON file with a list of servers. The file name and its place
differ per client; the entry looks like this:

```json
{
  "mcpServers": {
    "overfull": {
      "command": "overfull",
      "args": ["mcp"]
    }
  }
}
```

The server works on the folder it was started in. Clients that start servers from
their own folder (most desktop apps) need the project folder:

```json
{
  "mcpServers": {
    "overfull": {
      "command": "overfull",
      "args": ["mcp", "--cwd", "/path/to/your/thesis"]
    }
  }
}
```

The server can also be started in a subfolder of the project: it then works on
the nearest folder above that has `overfull.yml`.

`overfull` must be on the client's `PATH` (see [Install](./install.md)); otherwise
give the full path to the executable as `command`.

### In Docker, without installing anything

The check-only image (`ghcr.io/amet13/overfull:4-check`, no TeX Live) runs the
server too. Mount the project folder at `/work`:

```json
{
  "mcpServers": {
    "overfull": {
      "command": "docker",
      "args": ["run", "-i", "--rm", "--mount", "type=bind,src=/path/to/your/thesis,dst=/work",
               "ghcr.io/amet13/overfull:4-check", "overfull", "mcp"]
    }
  }
}
```

The image has veraPDF and poppler but no TeX Live, so it checks a document built
elsewhere; it has no `build` tool.

### MCP Registry

`server.json` at the top of the repository describes the server for the official
[MCP Registry](https://registry.modelcontextprotocol.io/) as
`io.github.Amet13/overfull`: the check-only image of each release, started as
above. Clients that read the registry can then offer to install it. The check
image carries the label `io.modelcontextprotocol.server.name` with that name,
which is how the registry checks that the image belongs to the entry. A daily
workflow lists each release there about a day after it is out; a client that does
not read the registry is configured by hand as shown here.

## Tools

| Tool | What it does | Arguments |
| --- | --- | --- |
| `check` | The report of `overfull check --json --max-problems 20`, without `evidence`: at most 20 problems of each rule, with the rest counted in each check's `omitted`. A long draft's full report is more than an agent can read; each `omitted` entry has a `cursor` that pages through the rest (see below). | `checks` (list), `profile`, `offline`, `main`, `maxProblems` (default 20; 0 for every problem), `cursor` |
| `cite` | The result of `overfull cite --json`: looks the work up and appends a verified entry to the project bibliography. | `query` (required), `key`, `author`, `year`, `dryRun` |
| `fix_preview` | The result of `overfull fix --json`: diffs of the mechanical fixes for the build log's errors, and what has none. It writes nothing and the server cannot apply them: a person runs `overfull fix --apply`. | `main`, `rule` |
| `pack` | The result of `overfull pack --json`: the files for an arXiv or camera-ready source archive (those the last build read, plus the `.bbl`), what was left out and why, and warnings. Writes `overfull-pack.tar.gz` in the project, or nothing with `listOnly`. It does not compile the archive: a person runs `overfull pack --verify`. | `main`, `stripComments`, `listOnly` |
| `explain` | What a rule id means and how to fix it; without `rule`, every rule id. | `rule` |
| `pages` | Renders PDF pages to PNG under `.overfull/pages` and returns the paths, with the images for up to five small pages. | `range` (required) |
| `doctor` | Which tools are available on this machine. | none |
| `build` | Only with `--allow-build`: the report of `overfull build --json` (compiles with `latexmk`). | `main`, `force` |

## Building

The server cannot build the document unless it is started with `--allow-build`.
Without it, a person must build first (`overfull build`, `make build` or the
editor's build). Until then `check` has no log or PDF to read: the server's
instructions, the `check` description and each skipped check's reason say that
a person must build the document first.

```json
{
  "mcpServers": {
    "overfull": {
      "command": "overfull",
      "args": ["mcp", "--allow-build"]
    }
  }
}
```

With `--allow-build` the server adds a `build` tool, and the client builds after
each change, then calls `check`. Use it only for projects you trust: `latexmk`
runs the project's `.latexmkrc`, which is Perl code, and `build.image` in
`overfull.yml` chooses the Docker image the build runs in.

## Results

Results are JSON in a text block, and also in `structuredContent` for clients
that read it. A problem with the call itself (an unknown rule, a missing PDF, a
reference that cannot be verified) comes back as a normal tool result with
`isError: true` and the message the command line would print, worded for a
client without a shell (it never asks the client to run a command). `check` returns
its report even when the report has failures; read the `status` of each check in it.

`check` declares the shape of its report as an `outputSchema`, so a client can
validate `structuredContent` or generate types from it. Fields may be added within
v4; none is removed or renamed.

To read a rule that `check` cut down, call `check` again with the `cursor` of its
`omitted` entry and the same other arguments. The result has the next
`maxProblems` problems of that rule, the other rules counted in `omitted` (each
with a cursor of its own), and a `page` object: `{ rule, from, to, of, next }`,
where `next` is the cursor of the following page and is absent on the last one.
Statuses and counts are always those of the whole run. Each call runs the check
again, so a page reflects the files as they are at that call.

`check` and `doctor` may contact reference indexes; pass `offline: true` to
`check` to stay local. `check`, `fix_preview` and `explain` change nothing in the project.
`cite` appends one entry to the bibliography, `pages` writes PNG files and `pack`
writes the source archive, all inside the project; `build` writes the build output. Clients that show tool
annotations will see `readOnlyHint: false` on those.

## What the server will not do

- It works only inside the folder it was started in. No tool accepts a working
  directory or an output path, and every file path goes through the same
  checks as the command line: paths outside the project and symlinks that lead
  out of it are refused.
- `cite` never invents an entry. Without a confident match it writes nothing and
  says so, exactly like the command.
- It writes only protocol messages to standard output. Logs go to standard error.
- A single incoming message may be at most 4 MB.

## Protocol

The server speaks MCP revision 2026-07-28 (requests carry the protocol version in
`_meta`; `server/discover` describes the server) and, for clients that have not
moved yet, the earlier `initialize` handshake (versions 2025-11-25, 2025-06-18,
2025-03-26 and 2024-11-05). It uses newline-delimited JSON-RPC over stdio, needs no
dependency, and exits when its input closes.
