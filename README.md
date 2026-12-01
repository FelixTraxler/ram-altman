# RAM Altman

A little TUI that shows which processes/tmux sessions are using your precious
RAM.

![RAM Altman ranking six tmux sessions by memory usage, with a combined total of 2.4 GiB](screenshot.png)

> "[...] it's quite terrible to have everybody have a bunch of the world's
> limited supply of DRAM sitting in their own computer." -
> [Sam Altman](https://cheekypint.transistor.fm/39/transcript#:~:text=But%20from%20a%20global%20allocation%20perspective)

For those reasons I restriced myself to a mere 16 GB of RAM (not because it is
too expensive) and need this TUI to find processes I can kill to free up my
scarce RAM.

## Usage

On Linux, open a terminal in the project directory and launch the dashboard with Cargo:

```sh
cargo run --release
```

The dashboard refreshes every two seconds. Apps are ranked by resident memory
(RSS), with a subtotal for the visible rows. Shared memory can count toward
more than one process.

| Key | Action |
| --- | --- |
| `1` | Group processes by app. |
| `2` | Group pane processes and their descendants by tmux session. Requires a running tmux server. |
| `+` / `-` | Show more or fewer groups. |
| `L` | Load a text file of personal app labels, one entry per line (e.g. `code=My editor`). |
| `Q` | Quit. |

For a one-time report of the five largest apps and their combined RAM, run
`cargo run --release -- --top 5`. Add `--tmux` to group by session or
`--watch` to keep refreshing the report.
