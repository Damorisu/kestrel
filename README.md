# Kestrel

A macOS app for coding agents and Markdown notes, written in dependency-free Rust. Terminal work opens in [Ghostty](https://ghostty.org).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/flow-dark.png">
  <img src="docs/images/flow-light.png" alt="The flow of a project. Cards for a workspace, agents, terminals and results are joined by arrows, and a matrix below counts who sent what to whom.">
</picture>

- Run and supervise coding agents per project and git worktree, with a shared timeline, a permission queue, and usage tracking.
- See what moves inside a project: a node view and a sender-by-receiver matrix of every instruction, command, and result between agents and background terminals.
- Let agents share work: give parts to helpers, ask for a second opinion, hand work over, or start at a set time.
- Run the setup commands and development servers of a project only after you have read and trusted them.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/note-dark.png">
  <img src="docs/images/note-light.png" alt="A note with properties, a picture, a callout and a table. Its backlinks, outline, tags and properties are listed beside it.">
</picture>

- Keep an Obsidian-compatible Markdown vault: wikilinks, backlinks, tags, properties, attachments, full-text search, and daily notes.
- Connect the two: agents search and write notes through a local MCP server, and every agent session becomes a note.
- Let agents organize sessions and notes into summaries, decision records, comparison tables, checklists, and diagrams (flowcharts, sequence diagrams, mind maps, timelines), saved as Markdown notes with Mermaid-compatible diagram blocks.

Status: in development. There is no release yet.
