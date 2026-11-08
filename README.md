# nb-storyboard

## Download and run

Download the archive for your Mac from the project's GitHub Release: `storyboard-aarch64-apple-darwin.tar.gz` for Apple Silicon or `storyboard-x86_64-apple-darwin.tar.gz` for Intel. Verify its entry in `SHA256SUMS`, unpack it, and run the included `storyboard` binary; it does not require Rust or other developer tools.

The release binaries are unsigned. On first run, remove the quarantine attribute with `xattr -d com.apple.quarantine storyboard`, or Control-click the binary in Finder and choose **Open**.

## Concept map

```text
Project
|- Scenes: ordered named groups of shots
|  `- Shots: graph nodes with story text, duration, and takes
|     `- Takes: alternate versions, each with an ordered strip of panels
|        `- Panels: storyboard images made of layers and strokes
|           `- Layers: image, text, solid, or box
|- Cuts: named alternative orderings; clips choose a shot/take and trim
|- Stickies: notes on the graph or pinned to an object
`- Sources: files gathered under sources/ and referenced by shots or takes
```

A shot remains one node even when several cuts use it. A panel is an image; a frame is only a unit of time.

## CLI walkthrough

Set `STORYBOARD` to the unpacked binary and run this from any writable folder. The commands make a four-shot project, render a panel and the story contact sheet, add a sticky, and undo that sticky. This is an executable example: the test suite runs every block marked `runnable`.

```sh runnable
WORKSPACE="${WORKSPACE:-$(mktemp -d)}"
PROJECT="$WORKSPACE/night-station"
version() { sed -n 's/.*"version":"\([^"]*\)".*/\1/p' "$1"; }

"$STORYBOARD" new "$PROJECT" --title "Night Station" > "$WORKSPACE/new.json"
VERSION="$(version "$WORKSPACE/new.json")"
"$STORYBOARD" add-scene "$PROJECT" --base-version "$VERSION" --author human --title "Platform" > "$WORKSPACE/scene.json"
VERSION="$(version "$WORKSPACE/scene.json")"

"$STORYBOARD" add-shot "$PROJECT" --base-version "$VERSION" --author human --scene scene-1 --title "Arrival" > "$WORKSPACE/shot-1.json"
VERSION="$(version "$WORKSPACE/shot-1.json")"
"$STORYBOARD" add-shot "$PROJECT" --base-version "$VERSION" --author human --scene scene-1 --title "Question" > "$WORKSPACE/shot-2.json"
VERSION="$(version "$WORKSPACE/shot-2.json")"
"$STORYBOARD" add-shot "$PROJECT" --base-version "$VERSION" --author human --scene scene-1 --title "Decision" > "$WORKSPACE/shot-3.json"
VERSION="$(version "$WORKSPACE/shot-3.json")"
"$STORYBOARD" add-shot "$PROJECT" --base-version "$VERSION" --author human --scene scene-1 --title "Departure" > "$WORKSPACE/shot-4.json"
VERSION="$(version "$WORKSPACE/shot-4.json")"

"$STORYBOARD" add-text "$PROJECT" --base-version "$VERSION" --author human --at 1 --text "A train enters the empty station." > "$WORKSPACE/text.json"
VERSION="$(version "$WORKSPACE/text.json")"
"$STORYBOARD" panel-image "$PROJECT" --at 1 --mode board --out "$PROJECT/.cache/panel.png"
"$STORYBOARD" cut-sheet "$PROJECT" --out "$PROJECT/.cache/cut-sheet.png"

"$STORYBOARD" note "$PROJECT" --base-version "$VERSION" --author human --kind todo --pin shot:shot-1 --text "Check the platform sign." > "$WORKSPACE/sticky.json"
VERSION="$(version "$WORKSPACE/sticky.json")"
"$STORYBOARD" undo "$PROJECT" --base-version "$VERSION" --author human
"$STORYBOARD" show "$PROJECT" --pretty
```

The render commands write `panel.png` and `cut-sheet.png` under the project's disposable `.cache/` directory. `show --pretty` prints the resulting sequence rather than requiring a JSON editor.

## Connect an agent over MCP

The server uses standard input and output. It is not registered automatically; choose a workspace whose children are storyboard projects.

For Claude Code, register the downloaded binary when you decide that machine should use it:

```sh
claude mcp add storyboard -- storyboard mcp <workspace>
```

For Codex, add the equivalent entry to its `config.toml`:

```toml
[mcp_servers.storyboard]
command = "/absolute/path/to/storyboard"
args = ["mcp", "/absolute/path/to/workspace"]
```

Both clients can read with `show`, `notes`, `history`, and `schema`; writes use the `base_version` returned by the previous read or write. Stickies are the shared note channel. The walkthrough's MCP evidence exercises the server directly over stdio, but no real Claude Code or Codex registration has run.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option. The bundled Noto Sans font is under the [SIL Open Font License](crates/storyboard-core/src/render/OFL.txt).
