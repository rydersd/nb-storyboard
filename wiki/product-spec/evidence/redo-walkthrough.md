# Task 9 release walkthrough evidence

Date: 2026-11-07

`cargo build --release` produced `target/release/storyboard`; `target/release/storyboard --version` returned `storyboard 0.1.0`.

## README CLI walkthrough

The following is the successful `sh -eux` transcript of the README block marked `sh runnable`, with `STORYBOARD` set to the release binary and `WORKSPACE` set to a fresh temporary directory.

```text
+ WORKSPACE=/tmp/nb-storyboard-t9-walkthrough.zKTPC8
+ PROJECT=/tmp/nb-storyboard-t9-walkthrough.zKTPC8/night-station
+ /Users/ryders/Developer/GitHub/nb-storyboard-t9/target/release/storyboard new /tmp/nb-storyboard-t9-walkthrough.zKTPC8/night-station --title 'Night Station'
+ VERSION=bb7cfcb4ad23fa63c42bb0ac35bd5798aca336e83879211c7de215cf826e7b08
+ /Users/ryders/Developer/GitHub/nb-storyboard-t9/target/release/storyboard add-scene /tmp/nb-storyboard-t9-walkthrough.zKTPC8/night-station --base-version bb7cfcb4ad23fa63c42bb0ac35bd5798aca336e83879211c7de215cf826e7b08 --author human --title Platform
+ VERSION=3bef81129619f74762ede5b53cbc1f00e0253a7ab133fe7d664a24b644a6e635
+ /Users/ryders/Developer/GitHub/nb-storyboard-t9/target/release/storyboard add-shot /tmp/nb-storyboard-t9-walkthrough.zKTPC8/night-station --base-version 3bef81129619f74762ede5b53cbc1f00e0253a7ab133fe7d664a24b644a6e635 --author human --scene scene-1 --title Arrival
+ VERSION=d48ce34d9c4127f8ed6399b252e830f0718b1e37aeb4b549a8333b7af65b45b1
+ /Users/ryders/Developer/GitHub/nb-storyboard-t9/target/release/storyboard add-shot /tmp/nb-storyboard-t9-walkthrough.zKTPC8/night-station --base-version d48ce34d9c4127f8ed6399b252e830f0718b1e37aeb4b549a8333b7af65b45b1 --author human --scene scene-1 --title Question
+ VERSION=7de7fa66efa056c0833423d2beef5324b9bc958c0d832522df3aa3c4b3f9bec6
+ /Users/ryders/Developer/GitHub/nb-storyboard-t9/target/release/storyboard add-shot /tmp/nb-storyboard-t9-walkthrough.zKTPC8/night-station --base-version 7de7fa66efa056c0833423d2beef5324b9bc958c0d832522df3aa3c4b3f9bec6 --author human --scene scene-1 --title Decision
+ VERSION=ff55a466228675eb54f6dac8130238cb49c50519645c73267642c56acb503d35
+ /Users/ryders/Developer/GitHub/nb-storyboard-t9/target/release/storyboard add-shot /tmp/nb-storyboard-t9-walkthrough.zKTPC8/night-station --base-version ff55a466228675eb54f6dac8130238cb49c50519645c73267642c56acb503d35 --author human --scene scene-1 --title Departure
+ VERSION=98a65893a11edc16d2ac1f21cdc84071ad9238f7aa471ae8cf5114ed80b310c2
+ /Users/ryders/Developer/GitHub/nb-storyboard-t9/target/release/storyboard add-text /tmp/nb-storyboard-t9-walkthrough.zKTPC8/night-station --base-version 98a65893a11edc16d2ac1f21cdc84071ad9238f7aa471ae8cf5114ed80b310c2 --author human --at 1 --text 'A train enters the empty station.'
+ VERSION=94bdc8ee10283c8e2c0176ab7dc077dee0a8705081754d43256f9adfb4d8750f
+ /Users/ryders/Developer/GitHub/nb-storyboard-t9/target/release/storyboard panel-image /tmp/nb-storyboard-t9-walkthrough.zKTPC8/night-station --at 1 --mode board --out /tmp/nb-storyboard-t9-walkthrough.zKTPC8/night-station/.cache/panel.png
{"path":"/private/tmp/nb-storyboard-t9-walkthrough.zKTPC8/night-station/.cache/panel.png","width":960,"height":792,"warnings":[]}
+ /Users/ryders/Developer/GitHub/nb-storyboard-t9/target/release/storyboard cut-sheet /tmp/nb-storyboard-t9-walkthrough.zKTPC8/night-station --out /tmp/nb-storyboard-t9-walkthrough.zKTPC8/night-station/.cache/cut-sheet.png
{"path":"/private/tmp/nb-storyboard-t9-walkthrough.zKTPC8/night-station/.cache/cut-sheet.png","width":1200,"height":639,"warnings":[]}
+ /Users/ryders/Developer/GitHub/nb-storyboard-t9/target/release/storyboard note /tmp/nb-storyboard-t9-walkthrough.zKTPC8/night-station --base-version 94bdc8ee10283c8e2c0176ab7dc077dee0a8705081754d43256f9adfb4d8750f --author human --kind todo --pin shot:shot-1 --text 'Check the platform sign.'
+ VERSION=39760b2146b5d95bfec52e69c72c7fe5a62f757f0d33f6b5678699bd1b8fc409
+ /Users/ryders/Developer/GitHub/nb-storyboard-t9/target/release/storyboard undo /tmp/nb-storyboard-t9-walkthrough.zKTPC8/night-station --base-version 39760b2146b5d95bfec52e69c72c7fe5a62f757f0d33f6b5678699bd1b8fc409 --author human
{"version":"94bdc8ee10283c8e2c0176ab7dc077dee0a8705081754d43256f9adfb4d8750f","summary":"undo 1 of 1 commit(s)","rebased":false}
+ /Users/ryders/Developer/GitHub/nb-storyboard-t9/target/release/storyboard show /tmp/nb-storyboard-t9-walkthrough.zKTPC8/night-station --pretty
SCENES

scene-1  Platform
  shot-1  Arrival (2.00s)
    take take-1  Take 1 (1 panels)
  shot-2  Question (2.00s)
    take take-2  Take 1 (1 panels)
  shot-3  Decision (2.00s)
    take take-3  Take 1 (1 panels)
  shot-4  Departure (2.00s)
    take take-4  Take 1 (1 panels)

SEQUENCE
  1  shot-1 / take-1  frames 0..48
  2  shot-2 / take-2  frames 48..96
  3  shot-3 / take-3  frames 96..144
  4  shot-4 / take-4  frames 144..192
STICKIES
```

Produced PNG sizes:

```text
2714549  panel.png       (960 x 792)
2978007  cut-sheet.png   (1200 x 639)
```

## Archive and unsigned-first-run check

A local archive containing `storyboard`, `LICENSE-APACHE`, `LICENSE-MIT`, and `README.md` was made from the release binary. Its SHA-256 was computed, the archive was unpacked, a test quarantine attribute was added and then removed with the exact README command, and the unpacked binary served help.

```text
d4068244bfdc5ccce0c03c85863de89d4edc20f9af16f905a70e44be4b0d23b7  storyboard-aarch64-apple-darwin.tar.gz
Create and edit a storyboard project

Usage: storyboard [OPTIONS] <COMMAND>

Commands:
  mcp          Serve MCP tools over standard input and output
  new          Create an empty project
  add-scene    Add a scene
  add-shot     Add a shot with a take and blank panel
```

## MCP stdio round trip

A Python scripted client launched the release binary with `mcp <temporary-workspace>`, initialized it, listed tools, made a project and shot, art-directed panel 1 with `add_text`, then rendered it. The render response began with an MCP `image` content block.

```text
initialize: storyboard protocol=2025-06-18
tools/list: 30 tools; add_text and panel_image present
art-direct: add_text created layer-1 at version 6f5b8a85c44f764d93b4838e38db543bc16dd3011c646e56681fe30ec9a845a6
panel_image: content blocks=image,text
```

No real Claude Code or Codex client round trip has run yet, and neither client was registered or had its machine configuration changed.
