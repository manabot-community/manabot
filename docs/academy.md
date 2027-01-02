# Academy

Academy is the browser UI for inspecting bots and replays. It ships inside the
`managym` distribution as `managym.academy`: the experience server, the built
Svelte client it serves, and the curated deck packs. The server owns
legality, hidden information and game state; the client renders viewer-safe
frames and returns Commands bound to the frame that offered them. Module-level
detail and demo walkthroughs live in [server guide](../managym/academy/README.md);
the wire contract is
[experience protocol v1](../protocol/experience-protocol-v1.md), with state
digests defined by [the state hash](engine.md#forks-replay-and-determinization).

- [Running Academy](#running-academy): install, launch, chosen games and replays, Pitfight, Python, training games, card art, trained bots, troubleshooting
- [Play a Pitfight battle](#play-a-pitfight-battle)
- [Shared decision surface](#shared-decision-surface)
- [Playing on the board](#playing-on-the-board)
- [Grouped decisions](#grouped-decisions)
- [Swapping sides mid-game](#swapping-sides-mid-game)
- [Previewing payments](#previewing-payments)
- [Pending input, waits and recovery](#pending-input-waits-and-recovery)
- [Choosing priority stops](#choosing-priority-stops)
- [Rematch, swap sides and resuming](#rematch-swap-sides-and-resuming)
- [Reading the history](#reading-the-history)
- [Inspect a replay](#inspect-a-replay): timeline, live Watch, perspectives and recovery
- [Choice navigation](#choice-navigation)
- [Presentation runtime](#presentation-runtime)
- [Playing a trained challenger](#playing-a-trained-challenger)
- [Attempts and history](#attempts-and-history)
- [Experience proof gate](#experience-proof-gate)

## One game, from setup to its recorded decisions

Academy has a single top bar (**Academy**, **Play**, **History**, theme) and
three views:

- **`/` (Play).** If you have an unfinished played game in progress, `/` opens
  straight onto its board at the pending decision. Otherwise it shows one setup
  screen: **Play vs Bot**, **Watch Bot vs Bot**, or **Pitfight**, with decks or
  presets, opponent, **Start**, and **Play again** for the last ordinary matchup.
- **`/games` (History).** Every game in `traces_dir`, newest first, with search,
  filters, and **Open a recorded game file**. Every row has **Replay**
  (`/replay?trace=<id>`), and every unfinished played game has **Resume**
  (`/?game=<id>`).
- **`/replay?trace=<id>` (Replay).** Step through any saved game — finished or
  unfinished — with analysis, **See its line**, and **Play on from here**. Bare
  `/replay` redirects to `/games`.

On setup, choose **Play vs Bot** or **Watch Bot vs Bot** and configure two
native seats. For each seat, choose a **Deck** and, for a bot seat, pick a
built-in bot or a **Registered policy** with optional **Search** for a
compatible policy. Built-in **Search 16/64/256** runs that many random playouts
per legal action without a policy; **Random** chooses uniformly among legal
actions; **Passive** passes when possible and otherwise takes the first legal
action. Seat 1 plays first; seat 2 draws first. Policies are chosen directly by
name and execution identity; their provider, artifacts and runner remain
available in details. **Browse decks and cards** opens the full deck browser;
imported sources and disclosure use the same admission checks for played and
watched games.

Closing the tab, quitting the browser, or restarting the server loses nothing:
`/` and History's **Resume** return to the same game, with the same game id and
recorded history, at the exact decision that was pending. Clicking **New game**
from a board opens setup in place with no confirmation dialog, leaving the
unfinished game resumable in History.

Hover or focus any visible card to read it; reading never sends an action.
**Open a recorded game file** in History opens any recorded game, from your own
loop, training or evaluation, without changing its original evidence. Replay links back to recorded positions, their legal choices and available
recorded policy/search evidence. For a game you played, **Play on from here**
forks any of your deliberate decisions into a new Play game, and **See its
line** plays out an analysing policy's choice from any analysed decision.

## Running Academy

The PyPI commands below apply once a release that includes Academy is
published. To try an unpublished candidate, build it with
[Build and verify](development.md#build-and-verify) and install its engine
wheel with the extra, in a fresh environment:
`uv pip install '<path>/managym-<version>-<python>-<platform>.whl[academy]'`.

```bash
uv venv --python 3.13
uv pip install --python .venv/bin/python --only-binary :all: 'managym[academy]'
uv run --no-project managym academy
```

```text
ACADEMY_PLAY_READY {"open": "http://127.0.0.1:8000", "traces_dir": "/home/you/academy/traces", "url": "http://127.0.0.1:8000"}
  Academy: http://127.0.0.1:8000
  Ctrl-C stops the server
```

Your browser opens at `http://127.0.0.1:8000` — straight onto the board of your
unfinished game if one is in progress, or onto setup with a game ready to start
against the default opponent. That is the whole installation: no manabot,
Torch, Node or Rust, and no checkout of this repository. The wheel carries the
compiled engine, the server and the built client. Cards show their Scryfall
art, which the server keeps on disk ([Card art](#card-art)). It makes no
other network requests while you play.

To skip the setup screens, name the game or the replay on the command line:

```bash
uv run --no-project managym academy play --deck ur_lessons --opponent-deck ./my-deck.txt --seed 7
uv run --no-project managym academy replay .runs/demo/games --game 3
```

The first opens the board already in that game; the second opens game 3 of the
games a training run recorded, at its first decision. See
[Start in a chosen game](#start-in-a-chosen-game),
[Open a replay directly](#open-a-replay-directly) and
[Launch from Python](#launch-from-python). To play against a model you
trained, or watch it play, see
[Play and watch a trained checkpoint](#play-and-watch-a-trained-checkpoint).
To look at a game your own training loop played, see
[Watch a game from your training loop](#watch-a-game-from-your-training-loop).

### Install

Academy needs ordinary CPython 3.12 or 3.13 on a platform with a `managym`
wheel ([supported platforms](engine-python.md)). Install into a virtual
environment with uv:

```bash
uv venv --python 3.13
uv pip install --python .venv/bin/python --only-binary :all: 'managym[academy]'
```

The `academy` extra adds the server's two dependencies, FastAPI and Uvicorn.
Keep the quotes: zsh treats unquoted square brackets as a pattern. Without the
extra, `import managym` works as before and `uv run --no-project managym academy` tells you what
to install.

### Launch

```bash
uv run --no-project managym academy                  # or: uv run --no-project python -m managym.academy
uv run --no-project managym academy --port 8001 --no-open --traces-dir ~/academy-games
```

| Option | Default | Meaning |
|---|---|---|
| `--port` | `8000` | Port to listen on |
| `--host` | `127.0.0.1` | Address to listen on |
| `--traces-dir` | `./academy/traces` | Where games are saved (also `ACADEMY_TRACES_DIR`) |
| `--no-open` | off | Do not open a browser window |
| `--policy` | none | Saved policy specification JSON; repeat for several. Its file stem is its launch alias. |

When the server is accepting connections it prints one `ACADEMY_PLAY_READY`
line, a JSON record with the server's `url`, the `traces_dir` in use and
`open`, the address the browser is sent to, and then opens that address in
your default browser. `open` equals `url` for a plain launch and points into
the game or replay for `play` and `replay`. On a machine without a desktop
(SSH, a container) pass `--no-open` and reach the port yourself.

These options go after `academy`, `academy play`, `academy watch` or
`academy replay` alike. Policy specifications name installed providers
([registering policies](#play-and-watch-a-trained-checkpoint)).

The default address is reachable only from your own machine. Academy is a local
tool with no accounts, no credentials and no per-browser privacy walls: every
game in `traces_dir` is readable and resumable from any browser that reaches
the server. Listen on another address (`--host 0.0.0.0`) only on a network
where you intend to share your local game store with everyone on it.

### Stop

Press Ctrl-C in the terminal that runs it. The server finishes its writes,
exits with status 0 and frees the port. An unfinished game stays unfinished,
with no winner invented: the next time you start Academy on the same
`--traces-dir`, opening `/` resumes it at its pending decision, and **History**
lists it with both **Resume** and **Replay**.

### Start in a chosen game

```bash
uv run --no-project managym academy play --deck ur_lessons --opponent-deck ./my-deck.txt \
    --opponent search --sims 64 --seed 7
```

```text
ACADEMY_PLAY_READY {"open": "http://127.0.0.1:8000/?launch=3f9c2a7be1d04c58", "traces_dir": "/home/you/academy/traces", "url": "http://127.0.0.1:8000"}
  Academy: http://127.0.0.1:8000/?launch=3f9c2a7be1d04c58
  Ctrl-C stops the server
```

The browser opens with that game dealt and your first decision pending. No
setup screen is shown, and nothing is chosen for you beyond what you named.

| Option | Default | Meaning |
|---|---|---|
| `--deck` | `ur_lessons` | Your deck: a bundled deck name or the path of a decklist file |
| `--opponent-deck` | `gw_allies` | The opponent's deck, named the same way |
| `--opponent` | `search` | `search`, `random`, `passive`, a registered policy alias, or `policy:<id>` |
| `--sims` | `64` | Random playouts per legal action for `search` |
| `--seed` | random | Deal seed, an unsigned 64-bit integer; the same seed and decks give the same deal |
| `--decklists` | `open` | `open` or `closed`: whether each player knows the other's list |

A decklist file is the UTF-8 `.txt` or `.dek` format Academy imports: one
`count card name` per line, with optional `Main` and `Sideboard` headings.
A bundled name always selects that deck, even if a file or directory has the
same name. Use an explicit path such as `./ur_lessons` to select that file.
Decks go through the same native admission as an imported deck in the browser
(the development format and supported cards, not tournament legality). When
either seat is a file, the game is recorded as an imported matchup: a bundled
deck on the other seat is admitted from its own list, and no curated asset
pack is attached.

The setup is checked before the browser opens. An unknown deck name, a
rejected decklist or an unusable combination prints one `ACADEMY_PLAY_ERROR`
line with the reason and exits with status 2.
Search needs open decklists. Every registered policy admits the selected decks
before loading; a baseline bound to specific decks refuses another matchup.
Missing or changed policy artifacts are refused with the provider's reason.

Once the game starts, the browser address updates to `/?game=<id>`, so
reloading the page returns to the same game and its pending decision — even
after an idle timeout or a server restart — and never deals again. To play
again with the same setup or reversed seats, use
[Rematch, Swap play/draw or Deal new decks](#rematch-swap-sides-and-resuming).
**New game** opens setup in place with the launched decks, opponent and
decklist mode selected, leaving the current game unfinished in **History**.
For imported matchups, setup shows both selected source files and their
editable lists; uncheck **Use imported decks for the next game** to choose
bundled decks instead.

The `?launch=<id>` address is good for as long as that server runs and starts
its game once (reloading before attach reconciles the same game). Opening
`/?launch=<id>` while another game is unfinished starts the launch and leaves
the earlier game resumable in **History**. Opening an unknown launch (for
example, an unstarted `?launch=` link after a server restart) clears it and
shows ordinary setup; run the command again to create a new launch.

### Open a replay directly

```bash
uv run --no-project managym academy replay games.jsonl
uv run --no-project managym academy replay .runs/demo/games --game 3
uv run --no-project managym academy replay Player.log --game 0
uv run --no-project managym academy replay duke-steuer-g5.log --cards cards.json
uv run --no-project managym academy replay <recording-id>
```

Pass a game file, a training run's games directory, or the recording id shown
in **History**. **Replay** opens at the first position or resumes a saved one.
The heading identifies the source as **Training game**, **Evaluation game** or
**MTG Arena log**. Other imports use **Recorded game**. [Replay controls](#inspect-a-replay)

Games managym recorded with forced-decision skipping enabled open with only
`managym` installed. That includes your own loop's
([Record games](engine-python.md#record-games)), a training run's, an
evaluation's, or a private snapshot replay exported by
`GameSnapshot.to_replay_json()` ([Save and restore game positions](engine-python.md#save-and-restore-game-positions)).
Replay includes choices by built-in seats such as `heuristic:64` and `random`.
Each choice opens from the seat that made it.
A record holds the seed, both setups, the actions, and any recorded boundary
interventions (such as library reshuffles, determinizations or counterfactual
state edits), so
Academy plays the game again through the engine, checks the recorded state
digests wherever the source retained them, and saves what it verified to this traces
directory as a finished recording. A snapshot replay carries its final digest.
It opens as a **Recorded game**, with Seat 1 at the bottom, Seat 2 at the top,
and **Show both hands** on across choices, consequences and the final board.
Both hands sit as upright card ribbons along the top and bottom edges of a
fixed battlefield: the active seat's ribbon glides open while the waiting
seat's stays tucked showing each card's name bar (hover or focus a tucked card
to peek and inspect it, or use **Show hand / Tuck hand** on that seat's plate).
Unchecking **Show both hands** switches to the acting view, which draws the
non-acting seat's hidden cards as backs while keeping any rules-revealed cards
face-up. Where the record changed or re-dealt the position, the move list marks
the first affected choice, including a built-in seat's forced choice, with a
note such as **Branch · libraries reshuffled**, **Branch · hidden
cards re-dealt** or **Branch · game state edited**, which jumps to that decision. Branch seeds stay private in
either view.
Academy saves its recording separately from the source file. Opening the same
file again returns to that recording. At each choice the panel shows what the chooser
recorded about it (the probability of each legal action, the value and the
update number) and **not retained** for whatever it did not record.

A game does not have to be whole to open:

| Heading | What you can step through |
|---|---|
| **Interrupted · saved recording only** | The run stopped during the game. Every decision up to the last recorded one, then the reason it stopped. No winner is shown. |
| **Stopped at decision N · saved recording only** | This engine did not reproduce the game from decision N: the digest differed, the recorded action was not offered, or the engine raised. Decisions before N are shown with the message; nothing after N is. |

The stop number includes the built-in seats' choices shown in Replay.

Neither can be continued, and no later board is invented. An opened recording
from a file is read-only: it only plays saved data, even when its game never
finished.

Any recording id in this `traces_dir` opens in any browser that can reach the
server, finished or unfinished, with no credential. Opened game files are saved
in `traces_dir` and open at `/replay?trace=<id>`. A managym game record
holds the deal seed and so both players' hidden cards. Share it as you would
share both hands. The viewer still shows each seat only what it could see,
and the file's run labels and build identities stay on the server.

Replay accepts `.json`, `.jsonl`, `.log` and gzipped files. For a directory,
it reads the `*.jsonl` files in filename order. `--game` takes either the game's
zero-based position (the order **Recorded game** lists in the browser) or the
first characters of its digest. A position takes precedence when both fit. A
file with one game needs no `--game`. Leave it off to see what is there:

```text
ACADEMY_PLAY_ERROR {"code": "replay.ambiguous", "message": ".runs/demo/games holds 40 games; select one by index or digest."}
  Select a game with --game <index-or-digest>.
  game  seed     stream  players       decisions  ended        digest
     0  9120443  0       jace vs jace  41         complete     5be01c9a2f31
     1  9120443  1       jace vs jace  57         interrupted  e07a44d1c8b2
     …
  20 of 40 shown
```

A record that retains step digests opens across unrelated card additions and
verifies each decision against its stable-key state digest; if a referenced
card, runtime token, rules behavior, or state-hash version changed, it stops at
the first differing decision (**Stopped at decision N · saved recording only**)
naming both builds. A record with a removed deck card, or a digest-less record
from a different card catalog, is refused with `replay.rejected`. The message
names the managym version, card digest, and engine digest that recorded it and
the ones running, so you know which build opens it. A record whose two players
had different decklist disclosure, or that was played without skipping forced
decisions, is refused with the reason.

For MTG Arena logs, Replay shows the positions the log recorded. It can show
cards outside the engine's catalog. The CLI looks for `cards.json` beside the
log and in its parent directories. Use `--cards` to select another table.
[Supported logs, card tables and recorded views](arena-export.md#watching-arena-logs-in-academy)

Files written by earlier releases still open: an evaluation's command trace
(`traces/<cell-id>.commands.jsonl.gz`), an exported training game, and a
training exposure receipt. Command traces and earlier exported games are
verified by manabot and need it installed beside Academy at the same release
version; everything else does not.

### Launch from Python

`managym.academy.launch` starts the same server from a script, a notebook or
a test, and returns the addresses instead of opening them unasked.

```python
from pathlib import Path

from managym.academy.launch import serve

with serve(port=0) as academy:
    game = academy.new_game(
        deck="ur_lessons",
        opponent_deck=Path("my-deck.txt"),
        opponent="search",
        sims=64,
        seed=7,
    )
    replay = academy.replay(Path(".runs/demo/games"), game=3)
    print(game.url)      # http://127.0.0.1:52114/?launch=3f9c2a7be1d04c58
    print(replay.url)    # http://127.0.0.1:52114/replay?trace=8b1e…
    academy.open(game.url)
    academy.wait()       # block until Ctrl-C
```

- `serve(host="127.0.0.1", port=8000, traces_dir=None)`
  starts the server on a background thread and returns once it accepts
  connections. `port=0` takes a free port; `academy.url` and
  `academy.traces_dir` report what is in use. It opens no browser.
- `academy.new_game(...)` takes the options of `managym academy play`. A deck
  given as `str` is a bundled deck name; a `pathlib.Path` is a decklist file.
  Opening `game.url` starts the game once and updates the page to `/?game=<id>`,
  so reloading resumes that game even across a server restart.
  `opponent` also takes a policy specification JSON as a `pathlib.Path`.
- `academy.watch(players=("challenger", "random"))` opens Play setup in
  **Watch Bot vs Bot** mode with exact seats selected and leaves **Start** to
  you. A string is a registered alias, `policy:<id>` or a built-in player; a
  `Path` names a saved specification.
- `serve(..., policies={"challenger": factory})` registers an already constructed
  policy factory directly. It needs no manifest or installed entry point.
  Each factory must create a fresh mutable session per game and seat.
- `serve(..., policies={"challenger": PolicySpec(...)})` loads an installed provider.
  `sources=[PolicySource("manabot", {"runs_dir": "runs/elemental-a"})]` lets
  that provider discover a run root. Sources belong to this server; no environment
  variables are rewritten. Each installed provider also discovers its ambient
  configuration once at server start, even when explicit sources are supplied.
- `academy.replay(source, game=None, cards=None)` takes a `Path` to a game
  file, an MTG Arena `.log`/`.log.gz`, or a directory of game files with the
  same `game` selection as the command line, or a recording id as `str`. Pass
  `cards` as a `Path` to a `cards.json` table when opening an Arena log that
  needs one outside automatic discovery. An integer `game` selects only a
  position; strings can also select a digest prefix.
- `launch.read_games(path)` lists the games of a file or directory as
  `RecordedGame` values (`index`, `seed`, `stream`, `players`,
  `decisions`, `ended`, `digest`), for choosing one in code.
- `new_game`, `watch` and `replay` return a `Launched` whose `url` opens that
  game, setup or replay. `academy.open(url)`
  opens it in the default browser; `academy.open()` opens Academy at `/`.

Leaving the `with` block, or calling `academy.close()`, stops the server and
frees the port; unfinished played games remain unfinished and resumable the
next time you open Academy on the same `traces_dir`.
`academy.wait()` blocks until Ctrl-C and then returns, for scripts that
should stay up while someone plays. One Academy runs per Python process:
a second `serve` before the first is closed raises `server.running`.

Every failure is an `AcademyLaunchError` with a `code` and a `message`, the
codes listed under [Troubleshooting](#troubleshooting); nothing is opened
when one is raised.

### Watch a game from your training loop

Ask the run to record games, then open its output:

```bash
uv run etude train manabot/recipes/local.py --experiment demo --config '{"record_games": 0.25}'
uv run --no-project managym academy replay ~/.etude/track/demo/out/games --game 0
```

The browser opens in **Replay**, headed **Training game**. Every decision the
two seats made is there to step through, with the board, the legal actions each
was offered, the probability the policy gave each one, its value estimate and
the update it was playing at. The policy is never rerun and no checkpoint is
loaded, so the directory opens on a machine that has never seen the model and
has no manabot. There is no export step.

`record_games` takes 0 (the default), 1 for every game, or a fraction between
them. A fraction selects games by their seed and stream, so it does not disturb
the run and the same run records the same games. All shipped self-play recipe
configs accept it alongside `statistics`, `diagnostics` and `stall_seconds`,
locally and in a launched job. The learner digest excludes these options.
Etude compares them with the rest of the recipe config on resume. The rows are written under the run's
`out/games/`, one file per producer; download that directory to open a remote
run's games. A game the run stopped
in the middle of is kept and opens as **Interrupted**.

A loop of your own records the same way by passing the capture options to its
collector:

```python
collector = open_collector(..., games_path=Path("runs/jace/games/0.jsonl"))
```

or, with no manabot at all, by stepping through a
[`ScalarCapture` or `RecordedVectorEnv`](engine-python.md#record-games).

**Who played.** The heading takes the players' names from the record: the
recipe's learner and opponents, first seat first. In one-model self-play both
seats are the learner, so both carry its name.

**A training game is not an evaluation game.** A training game is one the
collector played, with its exploration and whatever the policy was at that
update. To see how the current policy plays, run an evaluation and open one of
its games ([Watch a game from an evaluation](#watch-a-game-from-an-evaluation));
those are labelled **Evaluation game**. Neither is ever relabelled as the
other. Statistics over a recorded fraction describe that fraction
([Ask questions of recorded games](engine-python.md#ask-questions-of-recorded-games)).

| What you see | Cause and fix |
|---|---|
| `replay.missing` for `<out>/games` | The run recorded nothing: `record_games` was 0, or no selected game had started. Run with 1 or a larger fraction. |
| **Stopped at decision N** | This build does not play the game as the run did. The message names both builds; open it with the one that recorded it. |
| `replay.rejected` | A deck card is missing from this catalog, or a digest-less record came from another card catalog; the message names the build to use. |

Receipts and exported training games written by earlier releases keep opening.

### Play a game

Open Academy (`/`): if this browser remembers an unfinished played game
(`localStorage['academy.game']`), `/` opens straight onto its board at the
pending decision. Otherwise `/` shows the setup screen:

- **Play again** starts the same opponent, decks, play/draw seat, deal mode
  and stops as your last matchup in one click (or **Play** with the default matchup
  the first time). It starts with **Open hands** off, whatever the last game
  ended with. The last matchup is a browser preference
  (`academy.last-matchup` in local storage).
- Choose **Play vs Bot** or **Watch Bot vs Bot**, pick decks, an opponent,
  decklist disclosure, **Open hands** (Play only, off by default), deal mode
  and priority stops, then click **Start**.

Before a first matchup, setup proposes the default opponent and, where a deck
pool is installed, a dealt held-out deck for each seat. A matchup named by the
address, or the one just played, is never replaced by those defaults.

With closed decklists, the opponent's deck reads **Closed decklist** on the
board, in **History** (where the Deck filter does not find it) and in Replay
until the rules end the game; a finished game names both decks everywhere. A
side dealt from a deck pool is remembered as its pool, so **Play again** and
**New game** deal fresh decks, while **Rematch** keeps the decks just played;
"Your last matchup" names that side by its pool, never by the deck it dealt.

A deck saved from an import starts **Watch Bot vs Bot** as it starts a played
game, on either seat, against a named deck, a pool or another saved deck.

From a live board, clicking **New game** opens setup in place, with the matchup
just played selected and no confirmation dialog; the game you left stays
unfinished in **History** with a **Resume** link. Until it is resumed, `/`
opens setup rather than that game.

On [hosted Play](https://play.manabot.gg), new games start with open decklists.
Click the opponent’s **Library** to see the list and remaining unseen copies.
Their hand stays hidden by default.

Choose **See a reviewed game** in the Hub to follow a human player’s 19-turn
game against Manabot. The human player, labelled **You**, was on the draw
with a black, red and green TLA trophy deck. The game used closed decklists.
In **Key moments**, select **Activate ability: Omashu City** to compare the
player’s move with Manabot’s pick, **Cast Beifong’s Bounty Hunters**. Choose
**See its line** to watch how that choice plays out.

Open **Opponent** to switch from **Neural** to **Neural + Search**. Search
looks one decision ahead across four possible deals of unseen cards. Each
bot decision has about two seconds. If search runs out of time, Manabot
plays its original Neural choice. If Neural is still pending, Manabot passes
priority when possible or takes the first legal action. **Copy setup link**
includes the selected mode, and Review names it next to Manabot.

Open **Supported sets & cards** to search by card name
or browse set counts. Choose a set marked **17Lands** to switch to
**17Lands Limited** with all colors available.

Choose **Pool builder** to tune a 7-win 17Lands deck from the selected set
and colors. Select a card to move one copy between the maindeck and sideboard.
Adjust basic lands with **−** and **+**. The mana curve counts nonlands.
**Reset to 7-win build** restores the original list, which can have more than
40 cards. With exactly 40 cards, **Save to My decks** keeps the build in this
browser, or **Start game** plays it against a random trophy from the same set
or a **Mirror match**. Changing the set or colors deals a new pool.

Choose **Sealed pool** to build from scratch. Select a set, move cards from
**Remaining pool** into the maindeck and add Plains, Islands, Swamps, Mountains
or Forests freely. **Clear deck** returns your picks to the same pool.
**Deal another pool** starts over with a fresh draw. At exactly 40 cards,
save or start as in **Pool builder**. The remaining cards go to your sideboard.

Limited decks and pools come from [17Lands public data](https://www.17lands.com/public_datasets)
([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)). Academy reconstructs
Sealed pools from each event's main deck and sideboard. The builder reports
how many unsupported copies it removes when dealing.

Choose **Import deck** to start from a 60-card preset or paste your own
list. For 17Lands, copy the deck text and paste it here. You can edit the
cards and check the mana curve before you play. With 60 cards in your main
deck, **Manabot's deck** defaults to **Gauntlet** for both imported and saved
lists. Choose an opponent by archetype and format. The event link shows the
source, date, placement and published MTGO pilot.
For a mirror match, choose **Mirror match** instead. To bring a second list,
choose **Import opponent deck…**, pick a preset or paste a list, then
select **Start game**.

In local setup, expand **Import decklist files**
and check **Use imported decks for the next game**. Upload a UTF-8 `.txt` or
`.dek` file for both **Your deck** and **Opponent deck**, or paste each list
into its source box. Write one `count card name` per line, with optional
`Main` and `Sideboard` headings. Select **Check decklists**, correct any
reported lines, choose a built-in opponent such as **Search 64**, then select
**Start**. Imported decks use the development format and supported cards;
this is not tournament legality validation. Registered policies check the complete
setup, including imported lists, against their own admission requirements. Uncheck
the import option to return to bundled decks.
`managym academy play` starts the same game from the command line
([Start in a chosen game](#start-in-a-chosen-game)).

The game fills the window. Your opening hand appears in the centre of the
board. Once you keep, your hand sits along the bottom edge under your lands.
Your opponent’s hand sits along the top. The rail shows the stack, the current
decision and every legal choice.
Cards a legal action applies to are raised off the board; clicking one with a
single action commits it ([controls below](#playing-on-the-board)). Decisions with a single
legal action are taken for you and never shown. Reloading the page restores the
pending decision.

#### Refresh the Constructed gauntlet

From the repository root with development dependencies and the current Managym
extension installed, run

```sh
uv run --no-sync python -m managym.academy.gauntlet_refresh
```

Review both JSON files in `managym/academy/packs/`. The versioned
`constructed-results.json` records each finish, its source and retrieval date,
and card counts for the main deck and sideboard. The picker reads only
`constructed-gauntlet.json`.
To print the metagame and coverage worklist again or regenerate the opponents
after a card change, use the same command offline with `rebuild`.

```sh
uv run --no-sync python -m managym.academy.gauntlet_refresh rebuild
```

**What share means.** The sample covers the last 14 UTC dates in Standard,
Pioneer and Pauper. For each format, check the six most recent
[Magic Online Challenges](https://www.mtgo.com/decklists). Match published
lists to the final Top 8 by player ID. Skip events that redirect to the index
or show only a bracket. The percentage is the archetype's share of sampled
Top 8 lists in that format, including rejected lists. It measures finishes,
so frequent winners can appear several times.

**How opponents qualify.** The first matching main-deck card in the format's
ordered rules in [tournament_decks.py](../managym/academy/tournament_decks.py)
names the archetype. For example, Case of the Uneaten Feast identifies Standard
Orzhov Lifegain before Lunar Convocation can match. Unclassified lists count
toward share but never represent an archetype. Rank groups by share, then
alphabetically. Take the best-placing list in each group that passes native
admission with exactly 60 main and 15 sideboard cards. Break placement ties by
newest event, then source URL. Each **Reject** line links to the result and
lists missing cards or other failures. The summary ranks the ten most frequent
missing cards by the number of lists that need them. The picker takes one
opponent per format per round, up to six per format and ten overall. A failed
fetch, incomplete MTGO Top 8, missing format or fewer than six eligible
opponents stops the refresh before writing either file.

**Sources.** This manual refresh makes sequential requests, waiting three
seconds before GETs. Under `MANABOT_CACHE_DIR` (default `~/.cache/manabot`),
`tournaments/` caches MTGO pages for up to six hours within the UTC day.
The [Daybreak fan-site terms §§14.3–4](https://www.daybreakgames.com/terms-of-service?locale=en_US)
allow sharing game information subject to their conditions. This unofficial
fan project uses public results and card counts. Daybreak does not sponsor or
endorse it. Check the terms again before changing the use or scale.

With `TOPDECK_API_KEY` supplied through Doppler, the refresh also queries
the [TopDeck.gg API](https://topdeck.gg/docs/tournaments-v2) for completed
events with at least 64 participants. It waits 13 seconds before each bulk
search and checks up to six recent events per format. It caches public Top 8
lists for the UTC day, omitting player details and external deck links.
Data provided by [TopDeck.gg](https://topdeck.gg) when enabled.
Keep that credit visible, respect deletion requests and follow the
[Developer Terms](https://topdeck.gg/developer-terms). Never commit the key.
Without a key the sample uses MTGO alone.

### Play a Pitfight battle

Start Academy and open the Round 1 deep link (or switch to **Pitfight** on the
setup screen):

```bash
uv run --no-project managym academy
# open http://127.0.0.1:8000/?pitfight=round1
# (from a checkout: ./scripts/play -> http://127.0.0.1:5173/?pitfight=round1)
```

Click **Start battle** to play Round 1 with Build A, acting first against
**Heuristic**. Each player starts at 10 life with an empty library. Drawing
from it does nothing. There are no mulligans, decklists are closed, and the
stage sets the maximum hand size.

The result shows who won or why the battle ended in a draw, the loss reason,
life totals, poison counters, surviving Treasures and revealed Upgrades with
their chosen names. It counts the bot's face-down Upgrades without naming them.

#### Presets and deep links

| Address | Stage | What starts on the board and in hand |
|---|---|---|
| `/?pitfight=round1` | Stage 3 | 3-card hands, 3 basic lands, 10 life, 0 poison, 0 Treasures, no Upgrades. **Build A** is Mono-Red (`Bonecrusher Giant`, `Lightning Bolt`, `Captain Lannery Storm`); **Build B** is Jeskai (`Mantis Rider`, `Mother of Runes`, `Voice of Victory`). |
| `/?pitfight=carryover` | Stage 4 | 4-card hands, 3 basic lands, carried Treasures and poison, and Upgrades. **Build A** adds `Goldspan Dragon`, 2 Treasures, 3 poison, and a revealed `Muzzio's Preparations (Goldspan Dragon)`. **Build B** is Mono-Green (`Great Sable Stag`, `Kitchen Finks`, `Pugnacious Hammerskull`, `Prosperous Innkeeper`), 1 Treasure, 1 poison, and a face-down `Immediate Action (Great Sable Stag)`. |

Add `&build=a` or `&build=b` to choose which preset build you pilot (the bot
pilots the other), and `&start=play` or `&start=draw` to act first or second
(for example, `/?pitfight=carryover&build=b&start=draw`). A `/?pitfight=`
address preselects the setup screen and waits for **Start battle**; like other
explicit addresses, it takes precedence over an unfinished game remembered in
`academy.game` while leaving that earlier game resumable in **History**.

#### Editing your build and choosing an opponent

Expand the build editor on Pitfight setup to replace cards in your opening hand
(from the pinned 250-card Crucible pool) and change your 3 starting basic lands
(repeats allowed). Edits validate live against the native Pitfight rules: exact
stage hand size, pool membership, and per-seat singleton. Invalid drafts report
the native error with a next step; cross-seat uniqueness is never checked so
validation cannot leak the bot's build.

The opponent defaults to the built-in native **Heuristic**, which runs directly
from the standalone `managym[academy]` wheel with no `manabot` or Torch install.
**Random** and **Passive** are also selectable; Search and trained checkpoints
are not offered for Pitfight.

#### Upgrades, privacy and after the battle

Your Upgrades sit in the Command pill on your player plate. Face-down Upgrades
show their kind and chosen card name only to you and stay inactive until you
turn them face up through a normal priority offer (a zero-cost special action
that does not use the stack and keeps priority). Once revealed, an Upgrade is
visible to both players and listed in the battle result.

Both preset builds are public. Setup shows both opening hands, and the
catalog includes both sideboards and Upgrade names. You can know what the
bot starts with because it takes the other preset build. During play and
Replay, you see only what your seat can see. The bot's face-down Upgrades
appear as card backs and stay hidden after the result.

| Action on the result card | What carries forward |
|---|---|
| **Rematch** | Same scenario, both builds (including custom edits), opponent, and play/draw seat |
| **Swap play/draw** | Keeps your build (including custom hand and basics) and reverses who acts first |
| **Edit setup** | Returns to Pitfight setup with your current choices ready to edit |
| **Review this battle** | Opens `/replay?trace=<id>` from the first position |

- **Bot decision limit:** If a bot takes `1024` consecutive decisions without
  handing priority back, the battle ends as **Stopped — no result**
  (`decision_limit`, no winner or draw invented). The notice links **Open its
  Replay** and **Edit setup**.
  There is no total-decision cap while you are playing.
- **History, Resume and Replay:** Pitfight battles appear in **History**
  (`/games`) labelled **Pitfight · Round 1** or **Pitfight · Carryover** with
  opponent deck **closed** until completion and **Pitfight · Hidden build** afterward. Unfinished battles resume across
  tab closes and server restarts, and Replay shows **This game** numbers and the
  full decision timeline from your seat.
- **Unavailable on Pitfight:** **Open hands**, mid-game **Swap sides**, **Show
  analysis** (live and in Replay), Replay **Show both hands**, and Replay **Play
  on from here** are disabled on Pitfight battles. Pitfight battles do not
  overwrite your ordinary **Play again** matchup.

### Rematch, swap sides and resuming

Start a game against a registered policy or built-in opponent. When the game
ends, a result card sits over the board, which stays visible around it
(**Look at the board** folds the card to a corner). It says who won and how
("Heuristic · scripted went to −2 life on turn 9"), the final life totals, and
one line from the history: turns, and each player's spells cast and attacks.

| Action on the result card | What carries forward |
|---|---|
| **Rematch** | Both decks (including imported lists), exact opponent configuration, disclosure, **Open hands**, priority stops and your seat from the game just played |
| **Swap play/draw** | The rematch setup with your native play/draw seat reversed; your deck stays yours |
| **Deal new decks** | Same deck pools and opponent configuration, drawing fresh decks from the pools |
| **Review this game** | Opens `/replay?trace=<id>` from the first recorded position |

Priority-stop and **Open hands** changes made during play are saved into the
game's setup and carry forward into **Rematch**, **Swap play/draw** and **Resume**.

Academy names every opponent with how it decides: **Search 64 · search**,
**Heuristic · scripted**, **Passive · scripted**, a Manabot checkpoint by its
registered name (**<name> · checkpoint**). The setup picker,
the top bar and the result card use that full name. The opponent's plate is
titled with the short name ("Heuristic", "Search 64") and puts how it decides
in the caption beside the deck ("Scripted · GW Allies"), which wraps to a
second line rather than cutting a long deck name.

A trained or independent policy must first be registered with this Academy
server; see [Play and watch a trained checkpoint](#play-and-watch-a-trained-checkpoint).
The provider checks that it can play the selected decks and configuration.
Built-in opponents need no registration.

#### Choose the deal deliberately

**Fresh deal** is the default when no seed was supplied. Each started game gets
a new random seed, recorded with that game. **Repeat seed** keeps an explicitly
supplied seed, including one supplied with CLI `--seed` or Python `seed=`.
Enter a seed as a decimal unsigned 64-bit integer, from `0` to
`18446744073709551615`. The selected mode is visible before starting.

Rematching or swapping play/draw preserves this mode. Repeating a seed does not
repeat policy decisions, and swapping native seats changes which player gets
each seat's deal. These controls do not establish a paired evaluation.

#### Automatic resume across closes, idle timeouts and restarts

Suppose you start a game against a registered policy, make three decisions,
close the browser tab, stop the server with Ctrl-C, and start it again on the
same `--traces-dir`:

1. Open `http://127.0.0.1:8000` (`/`), or open **History** (`/games`) and
   click **Resume** (`/?game=<id>`).
2. Academy steps the engine through the stored record (rebuilding opponent
   memory without re-recording), installs the stored history
   unchanged, and lands on the board at your fourth decision — same game id,
   same recorded history. If the server stopped while the bot was replying to
   your last move, the bot finishes its reply on resume.
3. Make the fourth decision, then open `/replay?trace=<id>` to step through
   every decision before and after the restart in one unbroken record.

Every unfinished played game in **History** is resumable, not only the latest
one. Starting another game, closing the tab, 15 minutes of idle eviction from
server memory, and stopping/restarting the server never end a game; only rules
completion (`game_over`), hitting the consecutive bot-decision limit
(`decision_limit`), or a replay error (`record_diverged`) does.

- **Explicit addresses take precedence.** Opening `/` with `?launch=`, `?demo=`,
  `?pitfight=`, `?played_from=`, a Watch launch address (`managym academy watch`), or
  `?hero`/`?villain`/`?opponent` opens what the address asked for; any
  unfinished game remembered in `academy.game` stays resumable in **History**.
- **A game with nothing to resume.** The server refuses a resume with a code:
  `game_finished`, `game_is_watch`, `game_stopped` or `game_not_found`.
  Opening `/?game=<id>` for a finished or watched game redirects to its Replay
  (`/replay?trace=<id>`), always: reloading a result card opens the game's
  Replay, and the next game starts from setup's **Play again** or **History**.
  For a stopped one it shows setup with the reason and a link to its Replay. An unknown game id, or a game `/` remembered that is
  finished or stopped, clears `academy.game` and opens setup without comment.
- **Two tabs on the same game.** Opening `/` while another tab holds the game
  in progress opens setup with a **Play it here instead** link and leaves the
  other tab playing. Opening `/?game=<id>` (that link, or **Resume** in
  History) takes the game over and closes the older tab's socket.
  `localStorage['academy.game']` stores only the current game id, while each
  tab keeps its own in-flight Command envelope and last frame in
  `sessionStorage['academy.tab.<game>']`, so two tabs never overwrite each
  other's pending input.
- **Missing policy vs engine divergence.** If the stored opponent policy cannot
  be loaded (for example, the server restarted without `--policy` or a
  checkpoint was moved), Academy refuses resume with the load error, links to
  the game's Replay, clears `academy.game`, and leaves the game unfinished so
  restarting with the policy resumes it. If the engine no longer reproduces the
  stored steps (such as a rules change), Academy refuses with
  `"no longer plays as recorded at step N"`, marks the game `record_diverged`
  (no winner invented), clears `academy.game`, and links to Replay.
- **Unfinished Watch games.** Eviction or server restart stops live Watch
  production; the saved Watch game stays openable in Replay.

### Playing on the board

Choose **Keep hand** or **Mulligan** on the centre table or press the matching
number in the rail. After a mulligan, click one card per mulligan to put it
on the bottom of your library, deepest first. Each click is final. The table
shows how many you’ve placed, then offers Keep or Mulligan again.

The table also shows spell modes, Scry and Surveil. **Look at the board**
lowers it without answering. Press **Show** to return to the same decision.

During play, cards you can play are raised off the board with a soft shadow.
The others are dimmed.
Click a land to play it; click a spell to cast it, then follow its target and
payment prompts. A card with exactly one legal action commits that action when
clicked, and its accessible name says which action that is. A card
with several actions opens them beside the card; choose one, or press Escape to
close the list without acting. A card with no action sends nothing when
clicked.

You can also play or cast from hand by dragging (mouse, pen or touch). Press a
playable land or castable spell and drag it onto the battlefield: the full card
follows the pointer — even when lifted from a covered fan — while its slot stays
stepped back in your hand. Any lands the automatic payer would tap stay outlined
on the board, and a dashed frame over the battlefield names what releasing does
(**Play Island**, **Cast Lightning Bolt**, or **Choose how to play …** when the
card has several legal offers). Over your hand, the rail or the bars, the frame
softens and reads **Release to cancel**. Release over the battlefield to commit
a single offer — the card travels from where you dropped it onto the stack or
battlefield — or to open the card's choices at the drop point when it has
several; choosing an offer commits it, while **Cancel** or Escape returns the
card to your hand and restores focus to it. Release outside the battlefield, or
press Escape while dragging, to return the card with nothing sent. If the server
rejects a dropped play, the card returns to your hand and the notice explains
why. Discard and "choose a card" prompts in hand, and choices in an out-of-board
tray, stay click-only, and casting a spell stays separate from choosing its
target.

When a spell or ability asks for a target, click a legal target or pull a line
from the source — the casting spell or ability on the stack, or the asked
permanent on the battlefield — onto any legal permanent, player plate or stack
entry (including non-spell abilities). A dashed outline marks each legal
permanent while you drag. The outline turns solid when the line snaps to it.
When the line snaps to a target, the board previews any lands it would tap.
Release to choose that target, or release elsewhere or press Escape to cancel.

The board is split at the centre line: the opponent's creatures face yours,
with each side's lands and other permanents behind them. In live play, your
hand keeps its full row along the bottom for clicking and dragging, while the
opponent's hand runs along the top edge past their plate as a tucked ribbon of
card backs; any card the rules revealed (such as from Learn or Duress) sits
upright and face-up among those backs so you can hover or focus it to inspect
it, and turning on [Open hands](#open-hands-while-you-play) glides their actual
cards down face-up over their back row without shifting the battlefield. A
plate at the left of each half shows the player, life, any publicly declared
companion, zone counts (**Hand** is
a count only, or **Show hand / Tuck hand** on the opponent's plate while Open
hands is on), player designations (`Monarch`, `City’s blessing`, `Speed N`,
`Ring tempted N`,
and dungeon progress), scheduled or active player control and queued extra turns
(for example, after **Emrakul, the Promised End**'s cast trigger resolves, the
target's plate shows the scheduled control with its compensating extra turn,
then hands off at untap to the active control line beside the queued extra turn),
active player-level effects (flag statuses such as `Next creature
has flash`, `Can't power up`, or `Can't gain life`; counts for stacked spell-cost
reductions, damage modifiers, and extra land plays; and described player rules such as `Protection from each opponent`
from Absolute Virtue, `Protection from everything`, or granted permissions from
Gwenom, Remorseless, all also read in the plate's accessible label), and floating
mana as mana symbols, with any restriction or expiry written under them and
wrapped within
the plate ("Floating {R}{R} normally expires at step end" shows its pips, not
braces, and is never cut off); open a graveyard, command, or exile count to list its cards (inspecting **The
Ring** in the command zone shows temptation progress and only the abilities the
emblem has gained so far). Graveyard rows distinguish same-named copies
with captions such as `Spider-Islanders · discarded this turn`. A player who can be targeted has an
outlined plate. Identical permanents with the same effective abilities, status
and choices share a pile, its count after the top copy's name ("Forest ×4"; the
copies beneath show no name of their own). When copies on the board or in hand
are game-indistinguishable — nothing in the rules targets, enchants, pins or
otherwise distinguishes them — the engine offers one legal choice for the group
rather than one per copy. Every copy in the pile or in hand stays interactive
and sends that one offered Command when clicked or dragged, piles stay whole,
and **All legal choices** (as well as out-of-board trays for graveyard, exile
and sideboard picks) lists one row for the group. For example, with two
identical castable copies of a creature card in hand, **All legal choices**
shows one cast row and clicking or dragging either card casts it; any copy that
differs — an enchanted or targeted Forest, a creature with a counter, or a hand
card pinned by a reveal — keeps its own offer and its own row. Crowded rows shrink their cards and wrap onto a further line before
anything scrolls, and each half gives the crowded row more of its height.

Every card has a printed card's proportions (63:88). A permanent's name is on
a bar above its art, wrapping to a second line rather than being cut; its mana
cost is left to the hand and the inspection. The name bar carries the card's printed
colours: a pale tint in light mode and a solid bar in dark mode, white a
neutral ivory-grey and colourless a cool grey, a land the colour of its basic
land types, and a card of several colours blended left to right as printed
hybrid frames are. Power and toughness sit on a plate at the lower right, and
above it sit the permanent's active state chips, in priority order: damage
marked (`2 damage` in red), a small spiral mark when a creature is summoning
sick, active restrictions, statuses, and designations (`Can't be blocked`,
`Can't be blocked except by N or more creatures` — shortened to `N+ blockers` on
narrow cards — `Can't block`, `Can't attack or block`, `Doesn't untap`,
`Must attack`, `Phased out`, `Level N`, `Harnessed`, `Suspected`, `Prepared`,
`Monstrous`, `Ring-bearer`, `Left door unlocked`, `Right door unlocked`, `Powered up` / `Powered up ×N`, `Struck first`, or
`No abilities` / `Lost base abilities`), counters (`+1/+1`, `Charge ×2`), and
the effective battlefield abilities it has now (evergreen keywords, `Prowess`,
`Ward`, active `Firebending N`, and — on a permanent that has lost its base
abilities — any surviving activated abilities; anything granted by an effect or
another permanent is edged in green). Coloured mana symbols draw
their mana icons, tap and untap draw their arrows, generic and hybrid draw
circular pips, and colourless draws ◇ (including inside ability chips such as
`Ward {2}` and `{T}: Add {R}`). A tapped permanent turns a quarter onto its side,
in room its row keeps for it so it never covers a neighbour; its name bar stays
across the top.

Battlefield chips show what applies right now rather than static printed text.
For example, **Platypus-Bear** displays plain `Defender` when you have no
Lesson in your graveyard and strikes `Defender` through in muted ink once a
Lesson is in your graveyard to show it can attack; **Fire Nation Cadets**
displays `Firebending 2` only while a Lesson is in your graveyard; **Mai,
Jaded Edge** shows `Prowess`, and an Ally beside **Sokka, Tenacious Tactician**
shows green-edged `Prowess` alongside granted `Menace`; printed and granted
Ward show their cost (`Ward {2}`, `Ward—Pay 7 life`, `Ward—Discard a card`);
a nonbasic land such as **Dark Depths** under **Magus of the Moon** shows
`Lost base abilities` beside a green-edged `{T}: Add {R}` chip sourced to
**Magus of the Moon**, and a permanent enchanted by **Imprisoned in the Moon**
shows `Lost base abilities` beside `{T}: Add {C}` sourced to **Imprisoned in
the Moon** (if both apply, only `{T}: Add {C}` remains), whereas a stripped
permanent with no surviving abilities shows `No abilities` and a basic
**Forest** carries no extra chip;
and **Ty Lee, Chi Blocker** shows `Prowess` on the board while leaving `Flash`
to the inspection. When **Painter's Servant** chooses blue, **Painter's Servant** shows
`Chosen: Blue` on its tile (`chosen color Blue` in hover and Inspect) beside its
effective colour, a **Mountain** shows `Blue`, and a **Raging Goblin** shows
`Blue/Red` (`U/R` on a narrow card). As-enters anchor choices likewise appear
directly on the tile — for example, **Outpost Siege** displays `Khans` or
`Dragons` on the board (`chosen Khans` in hover and Inspect).
A permanent made colourless shows `Colorless`. The chip appears only when the
effective colours differ from the copiable colours (colourless when face down).
Permanents with different definitions, effective abilities,
effective colours, status, or turn history never share a pile, so a vanilla 1/1 Soldier token stays separate
from a Firebending 1 Soldier token, and a white prowess Monk Token stays
separate from a red one. Each attacker has a lane on the centre table,
with its blockers beneath it. Chips are placed whole and never clipped
mid-word. A narrow card can show `Firebend 2`, `Ward` or `Add {R}`. Hover the chip or
inspect the card for the full ability, colours, and Ward cost. Chips use the space beside
power/toughness when available. Hover a trailing `+N` for the hidden badges.
The inspection and the card’s accessible name include every badge. On a short
tapped card the count can sit beside the name. Something a spell on the stack targets has a dashed red edge.
Cards in hand have the type line under the name and the cost on the art; a hand
card's name stays on one line, shortened with an ellipsis when long, and its
full name is in the inspection.

While you may act, what you can act on is raised and what you cannot steps
back: a card in hand you cannot play now is dimmed most, a permanent of yours
nothing acts on is slightly muted, and lands and the opponent's side are never
dimmed. Summoning sickness is told by its spiral mark, not by more dimming. The
selected card, such as the spell whose targets you are choosing, rises higher
with a thin ink edge. In light mode the grounds are white and grey and what you
act with is charcoal; in dark mode they are near-black and it is near-white.
Academy follows the system setting. Card and player names, life, and the
rail's moves and legal choices are set in Spectral; everything else is in Work
Sans. The top bar shows the connection only when it has a problem.

Rest the pointer on a card for a moment, or focus it with the keyboard, to
inspect it: its rules text, type line and cost, starting loyalty for
planeswalkers (`Starting loyalty N`) and starting defense for Battles
(`Starting defense N`, on the battlefield and in visible zones), effective keywords, keyword
abilities (including `Flash`, and `Defender · can attack anyway` when Defender
is overridden), surviving activated abilities after ability loss, and granted
mana abilities while base abilities are intact (such as `{T}: Add one mana of
any color · Chromatic Lantern` on a **Mountain**, kept in Inspect and the card's
accessible name without crowding land tiles on the board), each
with why it has it (printed, the effect that granted it with source and
duration, the counter for a keyword counter such as a double strike counter, or
the permanent granting the ability, such as Sokka, Magus of the Moon, or
Chromatic Lantern), where
its power and toughness come from (printed or set,
counters, each effect by its source and duration, and whatever those do not
explain as "other effects"), and its full battlefield state (summoning sickness
in words, attacking or blocking, active restrictions from static abilities or
effects with their provenance — deduplicating static and continuous `MinBlockers`
rules with the same threshold — permanent status and designations such as
`Phased out`, `Level N`, `Harnessed`, `Suspected`, `Prepared`, `Monstrous`,
`Ring-bearer`, `Left door unlocked`, and `Right door unlocked`, changes to
effective colours, power-up activations, ability loss, and permanent history
such as `has dealt damage`, `has dealt damage this turn`, `tapped this turn`,
and counters put on it this turn by its controller or an opponent). For example,
a creature enchanted by Watery Grasp reads “Doesn’t untap · Watery Grasp”;
**Karakyk Guardian** still shows `has dealt damage` after dealing damage even if
an effect removes its abilities, and a creature that an opponent puts a stun
counter on shows `opponent put counters on it this turn: stun`.

When Painter's Servant names Blue, Inspect shows `Colors: Blue, Red from Painter's Servant`
for Raging Goblin and for Lightning Bolt in hand or on the stack. If Shimmerwilds
Growth sets a painted Mountain to Blue, Inspect names the Growth even though the
colour stays Blue. Recorded effects include duration, as in
`Colorless from Color spell, until end of turn`.

A recorded draw appears as
`Drawn this turn` in inspection and in the card’s accessible name. Revealing
a hand with Duress shows the cards’ identities while keeping draw history
private. A card that entered either graveyard this turn shows one arrival line
in inspection—`Discarded this turn`, `Put into the graveyard from the
battlefield this turn`, or `Put into the graveyard this turn`—and uses that phrase
in the tray card’s accessible name. Earlier turns, historical captures without
arrival flags, and imported MTG Arena logs omit the line. Older recordings without
extended permanent details still render plain `Defender`, effective keywords,
recorded effect statuses (including legacy `Harnessed`, `Suspected`, and
`ClassLevel` records with their provenance) and granted Firebending, and omit
`remaining_activated_abilities`, `granted_mana_abilities`, non-printed permanent
colour chips, static colour
sources, and the permanent damage/tap/opponent-counter history lines. The
inspection floats beside the card and closes when the pointer leaves, when you
click or when the game moves on; a card you just clicked does not reopen it
until the pointer leaves and returns; **Pin the card preview** in Settings keeps it in a pane in the left sidebar
instead, showing the last card you inspected while it is still shown: a card
or permanent while the board draws it, a name in History while its line is in
the history shown (stepping back before that line empties the pane, and
returning to it, from the same seat's view and line of play, restores it), and
a card a decision offers while that decision is shown. Changing the
perspective keeps a History name. Along
the bottom of the screen runs the step bar: the turn number and whose turn it is,
then one cell per step, a line between
phases, the current step shaded in that side's colour, and in each cell the stop for the opponent's turn above
the step's name and the stop for your turn below it. Press a stop to
change it (see [priority stops](#choosing-priority-stops)).

Your hand keeps the same space through combat and even when empty. Cards
sit side by side while the strip has room. As your hand grows, the cards
first shrink, then overlap. Each covered card shows its name and cost on
separate lines. Point at a card or focus it to see the whole card.

The rail flows from the past into the present:

- **History**: everything that happened, in the order it happened, grouped by
  turn, filling the upper rail. A move names the player who made it, and what
  followed from it is indented beneath it with the rule that did it. Select a
  line to see the board as it was after it; see [Reading the history](#reading-the-history).
  Priority-stop automation is marked **auto** and never counts as your move.
  A run of the opponent's and automation's priority passes folds into one
  quiet **passed** line that counts each one's passes; your own passes stay
  moves. Hover or focus a card name to see the card. Cards that attacked,
  blocked, were targeted or were dealt damage this turn are ringed on the board
  at now, and damage dealt this turn shows in the card's corner (while still
  marked on it) or on the player's plate ("−2"); transient board marks clear
  when the turn ends.
- **On the stack**: when spells or abilities are on the stack, they appear
  inline at the live tip of History (top first, pushing older history upward so
  the latest moves stay visible), each entry with its card, who controls it, and
  any cast-provenance badge for a keyword alternative (`evoke`), a marked
  printed alternative (`alternative cost`), or a permission (`flashback`),
  a `buyback paid` badge when the buyback cost was paid, and any spliced card names in
  resolution order (for example, `spliced Through the Breach → Goryo's Vengeance`),
  and, for a Compleated spell with printed Phyrexian symbols paid with life, the
  life-paid count (for example, `1 Phyrexian paid with life` or `2 Phyrexian paid with life`).
  An ability quotes its whole recorded text ("“Dragon Token — Whenever this
  attacks: add one {R}”", in its controller's words, with that controller
  beneath it; hover a cut-off row for all of it) and shows its source while
  that exact object is still visible: on the battlefield, a spell still on the
  stack (a cast trigger or cascade), a card in a graveyard, exile or the
  command zone, or a card publicly revealed in a hand to put the trigger on the
  stack (such as a miracle trigger), which stays there with its own choices. For
  a revealed miracle or a card revealed in hand to splice onto a spell on the
  stack, both seats see the same card’s thumbnail and printed face until the
  card leaves hand or the original spell or trigger leaves the stack. A spell
  copy keeps the names without extending the hand reveal. Splice picks stay
  private until the caster finishes choosing. Declining after a pick reveals
  the cards already chosen. An open or declined miracle reveal creates no
  trigger and reveals nothing to the opponent.
  An ability whose source is gone inspects as its kind and text. The recorded
  stack entries alone set the rows and their order. A stack entry an action applies to
  is outlined. A line joins every spell or
  ability on the stack to each of its targets. A spell you are casting, or an
  ability you are activating, sits at the top with a dashed border (**casting**,
  **activating**) from the moment you choose it, through its targets and
  payment, with lines to the targets already chosen; the card leaves your hand.
- **The decision** is pinned at the bottom of the rail beside your hand: who
  decides, what they are deciding ("Pay {1}{U} for Accumulate Wisdom"), the
  complete **Choices** list (expanded by default; press a number key to choose
  one of the first nine), and the action
  buttons. For mana payments the hint below the prompt says how to pay. It stays
  steady as different previews appear. Mana and tap symbols in rules text, the
  prompt, the stack, buttons, menus and choices render as symbols rather than
  braced text. **Rules detail** holds the engine's full instruction. Passing
  priority and paying a cost are the primary button (Space), labelled with what
  it does next: **Pass priority** while something is on the stack (the
  prompt names it: a spell by its name, an ability as "Your opponent's
  activated ability" or "Your triggered ability"), the step it moves
  to ("To combat", "To blockers"), or the cost ("Pay {1}{U}", with the lands it
  taps dashed on the board and named in the button's accessible name; see
  [Previewing payments](#previewing-payments)). The label stays on one line; a
  long one is shortened and its full text is the button's accessible name and
  tooltip. Declining, and a combat answer that does not name another creature,
  are rows of the list, never a card, so a click on a card never declines. Each
  choice has one row in the rail. The list stays open for the centre table.
  Otherwise, when some choice is on a card, the list folds from its
  count toggle, and while it is folded those answers are buttons under the
  primary one instead; a decision that is answers alone (a mulligan, a mode,
  yes or no) keeps its list and has no toggle. During a live
  grouped decision (combat or card arrangement) the raw single-step offers fold
  under a closed disclosure (see [Grouped decisions](#grouped-decisions)).

When the opponent takes more than 400 ms to decide, their plate lights up
and the rail names the operation. After a second it also shows elapsed time
("Search 64 is searching · 3 s"). Turn effects and damage summaries appear
below floating mana so the zone counts stay in place.

During combat, attackers move into lanes between the battlefields. Blockers
sit beneath their attacker. Scroll across the lanes to see a wide attack.
Cards move between zones (hand to stack, stack to battlefield, an opponent's new
card from their plate) instead of appearing, and a triggered ability's stack
entry leaves from the card it came from; with reduced motion they appear
in place and every fact above stays.

A declared companion appears beside its player's plate while it remains
outside the game. Hover or focus the card to inspect its art and printed
details. Both players can do this even with closed decklists. The rest of a
closed sideboard stays private. Older recordings without a card entry still
show the declaration by name.

When you can take your companion, the card shows a numbered choice such as
`Put Kaheera, the Orphanguard into your hand for {3}`. Click the card, its
label or its **Choices** row, or press its number key to pay and put it into
your hand. Taking a companion does not cast it or preview which lands will
pay. **Living Wish** offers the card in the tray instead.

Once the card moves, its pinned inspection clears and the plate keeps only
`Declared companion: Kaheera, the Orphanguard`. This public note never
reveals where the card went. Step back in Replay to inspect the outside card
and see the choices available at that point.

Choices with no card on the board, such as Lessons outside the game or
sideboard picks for **Living Wish**, appear in a tray over the board. Trays,
the inspection, menus and the result card are opaque and sit above the lines
between targets, so a line never crosses them.

Combat is drafted whole. At an attack, every creature that can attack is
outlined; click one (or focus it and press Enter) to add it to the attack or
leave it out, or press inside the battlefield rows and drag a box across the
creatures you want. Every declarable creature touching the box highlights as you
sweep and joins the drafted attack on release; dragging a box only adds (click a
creature or **Clear the draft** to remove one), and box selection starts only
inside the battlefield rows during an attack draft — never on player plates,
your hand, the rail or the bars, and never for lands or cards that commit one
action at a time. When a planeswalker can be attacked, choose the defending
player or a named planeswalker for each attacker; the confirmation lists those
assignments. Drafted attackers move into lanes with a dashed ring,
and a pile of identical creatures takes a count ("2 of 3 Tiger-Seal") in the
rail. Drag a blocker into a lane, or click the blocker and then the attacker
or its empty slot. Dragging draws a line and highlights legal attackers.
Release in a legal lane to assign or move the block. Release elsewhere or
press Escape to put it back without disturbing a blocker you clicked.
Click a blocker with one legal attacker to assign it immediately. Click it
again to remove the block. When grouped combat drafting is
unavailable and blocks are asked one creature at a time, dragging from the
blocker onto an attacker still draws a blocking line and submits that block. The
prompt reads the whole plan ("Attack with 3 · not with Tiger-Seal", "Badgermole
Cub and Ally on Invasion Reinforcements") and nothing is declared while
drafting. The engine still asks about one creature at a time — skipping later
identical copies after an earlier copy declines to attack or block, and offering
one target per group of identical unblocked attackers. Academy's read-only
grouped preview replays the draft on a copy of the game, maps any subset picked
from a pile of identical creatures onto the copies the engine asks, and returns
the exact answers that declare it, or the first one it refuses and why (a lone
blocker of a creature with menace, a creature that cannot attack). **Confirm**
(Space) commits the whole plan in one all-or-nothing request; if the plan is
refused or incomplete, the board stays unchanged and you can edit the draft and
confirm again (see [Grouped decisions](#grouped-decisions)). While a priority
stop updates, your draft and selected blocker stay in place. A reload keeps the
draft for the same decision in that tab. While a draft is open in live play,
each creature's own answers stay in the list of legal choices under a closed
**Each creature's choice** disclosure and are not numbered keys; choosing one
submits that single step as an ordinary command. Replay keeps them
listed, since recorded policy probabilities attach to them. **Pass turn** (F6)
passes priority until the turn ends.

Keys: `1`–`9` choose a numbered choice, Space presses the primary button (or
returns the board to now while looking back, unless a control with its own
action has focus), F6 passes the turn, ← and → step through the history, `?`
opens the shortcuts sheet (which also lists drag gestures), and Escape cancels
an active drag, closes an open list or, with none open, returns the board to
now — cancelling a drag does not also close a menu or clear a click-selected
blocker. Dragging adds no actions a click or key cannot take: short clicks
still act as clicks, floating card inspection stays closed mid-drag, a new
frame, disconnect or looking back cancels a drag with nothing sent, and
read-only recordings and Watch never start a drag. With reduced motion, dragged
cards, lines and selection boxes still follow the pointer directly, without the
return-to-hand or post-drop travel transitions.
**Settings** holds game controls, priority stops, live analysis and **Open
hands**, view options (including **Card art credits**), and **New game**.

While disconnected or waiting for a submitted choice, the board remains
readable and actions are unavailable. Reconnect or reload to recover the actual
pending decision. If a choice is rejected because the game has advanced, read
the refreshed prompt and choose again. A submitted action cannot be cancelled;
after commitment, costs and revealed information remain committed. Reloading a
configured launch resumes that game even after a server restart (`/?game=<id>`).
See [Pending input, waits and recovery](#pending-input-waits-and-recovery)
if recovery fails.

For bot inspection, switch setup to **Watch Bot vs Bot** or open any recording
in **Replay**. Their decision surface shows the acting seat's permitted view
and the complete legal choices for that decision. Recorded policy outputs
appear only when available; missing outputs are not reconstructed. See
[Inspect a replay](#inspect-a-replay).

### Grouped decisions

Multi-part decisions that belong to one rules choice — declaring attackers,
declaring blockers, arranging looked-at cards for **Scry**, **Surveil** and
**OrderLibrary**, and splitting piles for **PartitionPiles** — are drafted whole
and committed in one **Confirm**.

**Declaring attackers and blockers.** When you enter Declare Attackers with
three creatures that can attack, each declarable creature is outlined on the
board. Click a creature (or focus it and press Enter) to add it to the attack
or leave it out, or drag a box across the creatures you want; drafted attackers
move into lanes with a dashed ring, and a pile of identical creatures shows its
drafted count ("2 of 3 Tiger-Seal") in the rail. When the opponent controls a
planeswalker, drafted attackers default to the defending player and can be
retargeted individually on the board or from the rail's defender selector.
Each blocker's selector in the dock lists its possible assignments. You can
also focus a blocker, press Enter, then move to the attacker and press Enter
again. A blocker with only one legal attacker takes it immediately.
As you edit the draft, Academy asks the rules engine to preview
the whole plan on a copy of the game without changing the live state. If the
engine would refuse the plan — for example, a lone blocker on a creature with
menace, or leaving out a creature that must attack — its exact refusal reason
appears on that creature and the draft stays open for editing. Press **Confirm**
(Space) once to commit the entire declaration in a single request: either the
whole plan lands or none of it does.

**Arranging looked-at cards (Scry, Surveil, OrderLibrary).** Cards start
unplaced. Choose a destination under each card. Click a placed card to switch
sides, or use **×** to unplace it. **Confirm** enables when all cards have a
destination and the engine accepts the preview. Confirm once to submit.

- For **Scry**, choose **Top** or **Bottom**. Use the arrows to reorder
  cards on either side. Read both rows from left to right in draw order.
  The rightmost card in **Bottom** goes deepest.
- For **Surveil**, choose **Top** or **Graveyard**. The confirmation button
  names the exact commitment. Keeping two or more cards on top opens
  **OrderLibrary** as its own decision.
- For **OrderLibrary**, click each card in draw order, then use the arrows
  to adjust the order before confirming. The leftmost card comes first.
- **PartitionPiles** (2+ cards, e.g., Curator of Destinies): two buckets,
  **Face-up** (revealed to your opponent) and **Face-down** (hidden count only).
  Fact or Fiction reveals both piles and lets the opponent split them. Its
  buckets are **First** and **Second**, and the library's owner chooses which
  one to take. Cards start in the second bucket. Click a card or press
  **Swap piles** to adjust the split, then press **Confirm split** to submit
  it in one `decision_group_command`.

Combat grouping activates whenever at least one creature can declare, so
single-creature combat keeps the same drafting and Confirm controls. Scry,
Surveil, OrderLibrary and PartitionPiles activate when two or more cards remain;
a single remaining card stays a single raw choice.

**Raw per-step choices stay reachable.** The underlying engine still steps one
action at a time. During any live group, the rail keeps every legal single-step
offer under its collapsed disclosure. Choosing a raw offer submits that single
step as an ordinary Command; the next frame shows what has already committed
(as a read-only summary in the panel or on the board) alongside the remaining
items in the group.

**Recovery, privacy and recordings.**

- **All-or-nothing submission.** Nothing mutates while drafting. Pressing
  **Confirm** sends one `decision_group_command` bound to the active match, revision,
  prompt and frame hash. The server validates the whole plan on a clone before
  stepping the live game; a refused or incomplete plan leaves the board
  unchanged and keeps your draft with the engine's reason.
- **Reload and reconnect.** An unsubmitted draft is stored in this tab's
  session storage for that exact decision and discarded if the frame moves on.
  While a grouped Confirm is in flight, the draft stays visible and disabled.
  If the connection drops or the tab reloads before the reply arrives, recovery
  checks the pending `decision_group_command` against the server's accepted commands and
  either settles it or resends the exact submission — never applying it twice
  and never leaving a half-committed group.
- **Identical recordings and Replay.** Applying a group executes the
  exact sequential native actions in order and records one decision per native
  step, byte-for-byte equivalent to submitting one Command at a time. Replay
  and Watch never show grouped panels: they show every recorded per-step
  decision, legal offer and policy probability.
- **Purity boundary.** A group covers consecutive steps of one decision by one
  player and stops cleanly before any hidden-information reveal, draw, shuffle
  or opponent choice. Effects that fire after the group finishes — such as a
  spell that scries and then draws a card — run cleanly once the final Scry
  step commits.

#### Which multi-step decisions group

| Decision | Plan shape | Where the group ends | Status |
|---|---|---|---|
| Declare attackers / blockers (1+ creatures) | attackers list (optional planeswalker defender) / blocker → attacker pairs | declaration commits | Supported |
| Scry (2+ cards) | ordered top + ordered bottom | scry finishes | Supported |
| Surveil (2+ cards) | graveyard subset | graveyard picks commit; OrderLibrary follows as its own group | Supported |
| OrderLibrary top / bottom (2+ cards) | ordered list | last card placed | Supported |
| PartitionPiles (2+ cards) | face-up subset (remaining go face-down) | split finishes (opponent chooses pile next) | Supported |
| Multi-card subset picks (SelectCards max > 1, Discard 2+, OpponentSplitsRevealed, KeepCreatures) | subset within engine limits | selection finishes | Planned follow-up |
| Amount distributions (DistributeCounters, DivideAmount, AssignCombatDamage) | amount per recipient | amounts exhausted | Planned follow-up |
| OrderTriggers | trigger order | only while no trigger asks a mode or target between picks | Planned follow-up |
| Retarget, ManaUpfront, ManaSpend, OrderEntryChoices, OrderReplacement, OrderGraveyard | — | — | Stays sequential (later options depend on earlier picks, or raw single-step card order) |
| ManifestDread, ChooseToExile, DiscardFromRevealedHand, OrderMeldedCards, ExileLinked, LegendRule, ChoosePile | — | — | Single step |

### Swapping sides mid-game

You are on turn 4 playing UR Lessons against Reader piloting GW Allies, and you
want to play the position from the Allies side. Open **Settings** in the top
bar, go to **Game → This game**, and press **Swap sides**.

The board turns to the other seat in the same game: GW Allies' hand sits along
the bottom, **GW Allies** appears under **You**, and the same life totals,
battlefield, stack and turn stay in place. The live move list keeps earlier
moves and adds a **Swapped sides** divider. Reader takes over UR Lessons and
acts at once if that seat was to move. One press swaps without a confirmation
dialog; press **Swap sides** again at any time to swap back.

| What | After you swap sides |
|---|---|
| **Your hand, board and deck** | Flips to the other seat in the same game; the bot pilots the seat you left. |
| **Auto-tap and priority stops** | Stay with you; an active **Pass turn** (F6) yield clears for the new seat. |
| **Native mana payment and floats** | Stay with each seat as the game started. |
| **Show analysis** | If on, stays on and follows you to your new seat without holding play; earlier choices keep their **analysis shown** mark. |
| **Next game** (`Rematch`, `Swap play/draw`, `Deal new decks`) | Unchanged: the game's saved starting setup is untouched. **Swap play/draw** starts the next game keeping your deck and reversing play/draw. |

**Swap sides** is unavailable once the game is over, in **Watch**, or while a
bot retry (**Retry bot decision** / **Retry search**) is pending. If loading the
bot for the seat you are leaving fails, Academy
shows the reason under the button and leaves the live game untouched so you can
keep playing.

The game remains one game through the end:

- **History**: it appears once in **History** with each player in their final
  seat and deck.
- **Review and Analysis**: **Review** defaults **Perspective** to **Follow the
  chooser** so the bottom seat follows you across each swap (fixed Seat 1 and
  Seat 2 perspectives remain selectable, labelled by native seat and deck), names
  each seat by who piloted it at the shown position, marks each swap in the move
  list as **Swapped sides · Turn T** with a notice, and shows every decision you
  made before and after each swap. Post-game **Analysis** reads all of your
  deliberate decisions across both seats, **See its line** works from any
  analysed decision before or after a swap, and **Play on from here** places you
  in the seat you piloted at that decision.

### Previewing payments

You control two Mountains and a Forest, all untapped, and hold Badgermole Cub
(`{1}{G}`). Point at the Cub in your hand, focus it, or drag it toward the
battlefield. The lands the
automatic payer would tap get a dashed outline and a mark with their order and
what each adds: the first Mountain `1 {R}`, the Forest `2 {G}`. A planned land
in a pile of identical lands leaves the pile while the plan is shown, so each
planned land has its own outline and its mark sits at the same corner of its
art. Nothing has
happened yet; pointing, focusing and dragging before release send no action.
Pointing at a row of **All legal choices**, or snapping a targeting line onto a
target that previews a payment, previews that choice the same way.

Cast the Cub. At the payment prompt the same lands stay dashed and the primary
button reads **Pay {1}{G}**; its accessible name reads the plan, "Pay {1}{G} ·
Mountain, Forest". Press Space or the button to tap exactly those lands.

The preview is the automatic payer's own plan for the position in front of
you. Academy asks the game for it; the browser never works one out. What it
shows is what **Pay the cost** does, including the lands it keeps back for other
cards in your hand and any mana it would produce beyond the cost.

**Choosing sources yourself.** When a cost leaves a real choice of sources,
each land you may tap is raised.

1. To accept the plan, press Space or the primary button.
2. Point at another land to preview "tap this one, then pay the rest
   automatically": that land becomes `1` and the marks move. Pointing at any
   copy in a pile of identical lands previews tapping the copy the engine will
   tap. The prompt, the
   **Pay** button and the line under it keep describing Pay's own plan, so the
   rail holds still under the pointer.
3. Click a land to tap it. It shows as tapped, its mana appears on your plate,
   and the plan for the rest is asked again and redrawn. Tap another land or
   press Space to finish. When your tap leaves no choice for the rest, the game
   finishes the payment at once, tapping what the plan showed.

A cost with no strategic source choice pays as soon as you cast, with no
payment prompt, so the marks you see while pointing at the spell are where you
see those taps beforehand. That applies to dual lands and other simple
choice-of-color sources just like basics — casting a `{1}{W}` spell with
Kyoshi Village and one Plains, `{2}{R}` with four identical Mountains, or
`{1}{G}` with Kyoshi Village and two Plains all finish without stopping
(tapping only Kyoshi Village and one Plains in the last case).

When a real choice stays open — such as Kyoshi Village and three identical
Plains for `{1}{W}` — **All legal choices** lists three rows:
`Tap Kyoshi Village for {G}/{W}` (or `Tap Birds of Paradise for any color`), one
`Tap Plains for {W}` shared by all three Plains, and `Pay the cost`. Clicking
any of the three Plains on the board taps a Plains and finishes the payment.
Selecting a choice-of-color source asks you to pick a color only when its colors lead to
different remaining options, spent colors or floating mana; if every color
finishes the same way, the color prompt is skipped. Under **Manual** payment, sacrificing a
Treasure, paying life or a filter fee, and exiling Simian Spirit Guide from
hand prompt you when there’s a choice. Each activation names the source, cost
and effect. **Tap Omashu City for {R}/{G}** makes mana. **Activate Omashu
City: {4}, {T}, Sacrifice this: Draw a card** costs you the land.

**Mana payment** defaults to **Manual**. With **Automatic**, the engine
selects sources, colors and spending after you accept a cost. For mandatory
costs it tries permanents before exiling a card from hand. You still choose
whether to pay optional costs, which spells to cast, and which abilities to
activate.

When you tap a Mountain toward a spell that costs {1}{R}, the payment prompt
reads “{1} left · {R} floating”. The red mana stays in your pool until you
pay. Restricted mana that cannot pay this cost still appears in the pool
without reducing the balance.

Hosted games use **Only when usable** for you. Tap a source at priority
to float mana before casting. Your plate shows the mana until you spend it or
the step or phase ends. In local setup, **Mana floats** defaults to **Off**.
Choose **Only when usable** to float when a legal action can spend mana or
tapping the source can trigger an ability. Usable also offers an activation that pays life,
sacrifices a permanent or has another effect. **All** offers every legal
mana activation at priority. With **Manual** payment you can select these abilities and choose a land’s output while paying. A deliberate float at priority also lets you choose its output. The setting follows you when you use **Swap play/draw** for the next game; swapping sides mid-game keeps each seat's native mana settings as started while browser **Auto-tap** stays with you.
Your priority stops still determine which windows pause for a decision: with
**Full control** off, priority pauses only when you also have a
non-mana play. Turn it on to pause solely to float mana.

**When there is no plan to draw.** The primary button then shows only the
cost, and a line under it says why when the game does:

| The game says | Meaning |
| --- | --- |
| A choice is needed first | X, an optional or alternative cost, an additional cost or a target can still change the price. Nothing is marked until that choice is made; the plan returns at the completing target or at the payment prompt when there is one. When the announced cost leaves no real source choice there is no prompt, and the cost is paid as soon as the last choice is made. |
| No sources needed | The cost is zero or your floating mana already covers it; the button reads "· floating mana". |
| No automatic payment | The automatic payer cannot fund this cost with its available taps. Use an offered mana ability and make its choices first. |
| Nothing | There is no automatic payment to preview. When choosing which floating mana to spend, choose the unit directly. Choice-output mana abilities and mana abilities with their own fee also have no preview. |

Mana with a spending restriction, an effect when spent or an end-of-combat
expiry is written under the pips on your plate. Restricted amounts are part of
the pool, not extra mana.

**Proposal and commitment.** A dashed outline means "would tap". A tapped
land means "has tapped". The pips on your plate are the only statement of mana
you actually have. Moving the pointer away changes nothing in the game. A
tapped source stays tapped and its mana stays in your pool until it is spent or
empties; there is no undo and no refund for a tap you regret.

**When a plan goes away.** A plan belongs to one decision. Submitting an
action, a new decision or a lost connection clears it, and an answer that
arrives late for an earlier decision is discarded. If the request fails, the
line under the button says so; **Pay** still pays automatically and every legal
choice stays usable. After a reload or reconnect in the same tab the pending
payment is restored and its plan is asked for again. Nothing about a plan is
saved in the recording or the browser.

Replay and Watch history show the taps and spending that were recorded.
They show no plan: a preview was never part of the recording, and a live game
is never consulted to decorate a recorded position.

### Pending input, waits and recovery

Cast a spell, then follow its target and payment prompts. If the bot's next
decision fails, your submitted choice stays committed and the board stays
visible. Read the failure, then choose **Retry bot decision**, or **Retry search**
for a search failure, when offered. Retrying asks the same bot to finish its
pending decision; it does not cast your spell again. Academy acknowledges your
committed choice before starting the following bot work. Its receipt remains
fixed while later bot actions advance the board.

**Who chooses.** Read the chooser and requested input beside the current prompt.
The player choosing can differ from the player whose turn it is. Target and
cost prompts identify their source and required input. Finish a pending target
or cost choice before trying another spell. The rail's list keeps the complete
legal choices accessible. A pending cost can require a deliberate
mana activation before **Pay the cost** becomes available;
[Previewing payments](#previewing-payments) covers what **Pay the cost** would tap. Mana you have produced
and not yet spent appears as a floating-mana readout beside the board, by
color, until it is spent or empties. The list is the complete
set of legal actions at this decision. Academy does not say why an action is
absent from it: a card with no listed action has none right now, and its
details show its printed text and current state, not a reason.

**What is taking time.** Live status distinguishes loading a bot, choosing its
action, searching and advancing the live game. When a wait lasts more than a
second, elapsed time shows how long that operation has been running; it is
not a completion estimate. Recorded playback shows saved choices and
consequences without running a bot. Looking at an earlier line of the history
changes only what the board draws. **Disconnected** or **Reconnecting** takes
precedence when the connection cannot confirm the live state. The last board remains readable, with submission
disabled until recovery confirms the current decision.

**Retrying a bot.** An unsuccessful bot proposal leaves its native decision
unchanged. Retry is explicit; reloading, reconnecting or changing priority stops
does not retry it or select a replacement action. Costs already committed by
earlier choices remain spent. If the bot cannot safely continue, Academy
explains why retry is unavailable; start another game explicitly. A bot-load
failure leaves setup available to correct the selection and try again.

**Starting Watch.** Loading identifies each seat and shows elapsed time before
the recording opens. If a start reply is lost, the next **Start watching** in
that tab checks the retained setup attempt; it cannot create a second pair of
bots or apply changed form choices to that attempt. A missing setup after a
server restart is reported explicitly; choose Start again to submit a new
attempt. While a live decision is being produced, you can read earlier saved
positions. **Live frontier** status stays separate from the selected recorded
position and names the revision it belongs to.

**Recovering a submitted choice.** If the connection drops just after you act,
reconnect or reload in the same tab and wait for recovery before choosing again.
Academy keeps the unresolved submission in that tab's
`sessionStorage['academy.tab.<game>']` and checks whether it was accepted. If it
must resend, it resends that exact submission so an accepted choice is not
applied twice. If the decision has moved on (including across a server restart,
where prompt ids advance past every stored prompt id), Academy reports the
stale outcome and refreshes the board. Going back or clearing a selection
cannot cancel a submission.
In live Watch, recovery checks the recorded position before another step;
do not repeat a step just because its reply was lost. If that read fails,
**Refresh saved head** must establish the frontier before production is available.
After a bot failure, recorded navigation remains available, but playback stops
at the live edge. Only **Retry bot decision** or **Retry search** retries it.

**Across idle eviction and server restarts.** A game with an open board never
idles out, however long you think. A game nobody has open leaves server memory
after 15 minutes, and neither that nor a server restart ends it. Reloading the
page, opening `/`, or pressing **Resume** in **History** rebuilds the live game
by stepping the engine through the stored record and resumes at the exact
pending decision with the same game id and history. Rebuilding a game advances
its revision, so a choice submitted before the game left memory is refused as
stale and the board shows the recovered decision to choose again. Academy never
silently deals a replacement or replays a stale submission into a newer state. If the opponent's policy
cannot be loaded on resume, Academy shows the error with a link to **Replay**
and leaves the game unfinished so you can restart with the policy and resume.
If the engine contradicts the stored steps, Academy refuses with
`"no longer plays as recorded at step N"`, marks `record_diverged` (no winner
invented), and links to **Replay**. Unfinished Watch games are not rebuilt
after eviction or restart; they stay readable in Replay.

Back, Escape and clear controls discard only unsubmitted local selections.
Once an action commits, its costs and revealed information remain committed.
Cancellation is possible only when the current legal choices explicitly offer
it; there is no general browser undo.

### Choosing priority stops

Attack with Savannah Lions while holding Razor Rings and the mana to cast it:
with default stops, Academy pauses in **Declare attackers** (and again in
**Declare blockers** after blocks, while creatures are still attacking) and
offers **Cast Razor Rings**. The step bar along the bottom shows filled squares
on **Attackers** and **Blockers** for both turns. On a turn where nobody
attacks, or when you have no legal non-mana play, combat runs straight through
and each automated pass is marked **auto** in the history.

To hold up a response at another step — such as the opponent's upkeep — press
the upper stop in the **Upkeep** cell of the step bar, or open **Settings → Stops** with
**Full control** off and check **Upkeep** under **Opponent turn**. Press an active stop such as **Attackers**
or **Blockers** on the step bar to change it to **Once** or **Off**.

Each stop on the step bar has three states, and a press moves to the next:
**Off** (a hollow square), **Every time** (filled) and **Once** (a dot inside).
A once stop pauses the next time the game arrives at an eligible window for that
step on that turn and then turns itself off; the history says so ("Stopped
once at Upkeep on the opponent's turn; that stop is now off"), marked as
automation like the passes Academy makes for you. A once stop on **Attackers**
or **Blockers** waits for a combat with attacking creatures before spending
itself. The Menu shows a once stop as checked. The stops are one Tab stop: arrow
keys move between them, up and down between the two turns, and Space or Enter
presses one. Stops are a setting of live play: a recording's bar shows only the
steps of the turn, with the current one marked. A stops change on a finished
game's result card is this browser's preference for the next game; the finished
game and its record do not change.

**Your turn** and **Opponent turn** say whose turn contains the window. The
available steps are upkeep, draw, first main, beginning of combat, declare
attackers, declare blockers, combat damage, second main and end step. With
**Full control** off, a priority window pauses only when you have at
least one legal play other than passing priority and activating mana abilities
(untapped lands or mana-producing abilities alone never hold priority, even with
**Mana floats** enabled), and either the stack is nonempty (with stack stops on)
or the current step is checked. **Declare attackers** and **Declare blockers**
stops hold only while creatures are attacking. When no creature is declared as
an attacker or enters attacking, the engine skips **Declare blockers** and
**Combat damage** entirely (CR 508.8) and **Declare attackers** auto-passes.
If every attacker leaves combat before blockers, the engine still enters
**Declare blockers** and the stop auto-passes. To pause during an empty combat,
set a stop on **Beginning of combat** or turn on **Full control**.

| Setting | Default and effect |
|---|---|
| **Full control** | Off. Turn it on to pause at every priority window with a real choice, including empty combat and mana floats. It sets the move pace to **Study** and pauses **Auto-tap**. Turning it off restores your pace, Auto-tap preference and priority stops. Press **Ctrl** for Full control through the next payment or **Shift+Ctrl** to hold it across turns. |
| **Your turn** | Stops in **First main**, **Declare attackers** (while attacking), **Declare blockers** (while attacking) and **Second main**. |
| **Opponent turn** | Stops in **Declare attackers** (while attacking), **Declare blockers** (while attacking) and **End step**. |
| **Stop when the stack offers a response choice** | On. Pauses whenever the stack is nonempty and you have a non-mana play, even at an unchecked step. |
| **Reset to defaults** | Restores these settings. |

Changing a stop can immediately advance the game. Target, payment, Learn,
attack and block decisions still appear whenever they offer a choice; stops
only govern priority passing. Sole legal actions are skipped in either mode.
Settings are remembered in this browser, and reconnect restores the active
game's server settings.

When **Pass Turn (F6)** is available, activating it yields through priority
windows, including checked stops and stack responses, until the turn ends or
a non-priority decision needs you. In **Full control**, priority windows continue to appear. Automatic passes are
marked **auto** in the history and recording. The move pace does not change
these settings.

### Reading the history

The opponent casts Lightning Strike at your Earth Kingdom Jailer, and its
Vengeful Bloodwitch drains you when another of its creatures dies later in
the turn. When the decision comes back to you, the rail's **History** reads:

```
Turn 6 · Heuristic
Cast Lightning Strike, targeting Earth Kingdom Jailer
  3 damage to Earth Kingdom Jailer
  Earth Kingdom Jailer died · lethal damage
Attack with Gray Ogre
  South Pole Voyager blocked Gray Ogre
  Gray Ogre died · lethal damage
  Trigger · Vengeful Bloodwitch, targeting you
Vengeful Bloodwitch's trigger resolved
  You lost 1 life (now 17)
  Heuristic gained 1 life (now 21)
```

For anything that changed on the board, the history says what happened, in
what order and why.

**What happened.** A move is something a player chose to do (cast, activate,
play a land, attack, block, pass) and sits at the left edge. Turn-based
actions, state-based losses, and triggers with no recent cause also appear at
the left edge, naming their rule or source instead of a player move. The lines
indented under a line are what followed from it: damage, deaths, destruction,
exile, token creation, power/toughness changes, control changes (and their
cleanup return), counters, triggers reaching the stack (including revealed
miracle triggers for both seats), abilities resolving or being countered, coin flips
(single flips such as **The Gold Saucer**, or multiple flips coalesced into one line), turns
scheduled to be skipped and skipped turns executed at turn boundaries, cards
drawn, discarded, milled ("You milled Grizzly Bears and Forest"), revealed or
sacrificed, a library searched, a scry or surveil, an optional mill skipped for
a short library ("You couldn't mill 2 cards · not enough cards in library"),
life gained or lost other than by damage, becoming the monarch (`You became the
monarch` / `Heuristic became the monarch`), voting for a permanent (`You voted
for True-Name Nemesis` / `Heuristic voted for Grizzly Bears`, appearing as each
vote commits before the next player votes), a player losing. For example,
activating **Ral Zarek, Guest Lecturer**'s −7 and winning three of five flips
records:

```
Activate Ral Zarek, Guest Lecturer, targeting Heuristic
  You flipped 5 coins: 3 heads, 2 tails
  Heuristic will skip their next 3 turns
```

When your turn ends, the rail notes `Heuristic skipped a turn` before your next
turn starts. Resolving **Council's Judgment** on a split vote records each vote
as it happens and the simultaneous exile once voting finishes:

```
Cast Council's Judgment
  You voted for True-Name Nemesis
  Heuristic voted for Grizzly Bears
  True-Name Nemesis and Grizzly Bears were exiled
```

An ability names its targets as a spell does. A fact about a card you may not
see names it by role ("a card", "a permanent"). Tapping for mana is never a line.

**In what order.** The list is strictly the order things happened and is never
rearranged. A spell that resolves with nothing in between (ignoring priority
passes) reads as one folded line with its consequences beneath, as Lightning
Strike does above. When a resolving spell or ability suspends for a choice
before producing any visible effect — such as **Petrified Hamlet**'s trigger
asking you to name a land — its `"resolved"` line waits while that prompt is
open and appears once a consequence happens or resolution finishes (an
intervening-"if" trigger that fails its check on resolution under CR 603.4 prints
no `"trigger resolved"` line). When something happened in between, such as your response,
the resolution is its own line in its own place:

```
Cast Lightning Strike, targeting Earth Kingdom Jailer
You cast Accumulate Wisdom
  You drew a card
Lightning Strike resolved
  3 damage to Earth Kingdom Jailer
  Earth Kingdom Jailer died · lethal damage
```

Selecting "Lightning Strike resolved" marks its cast above. A triggered
ability whose event is long past, such as one at the beginning of upkeep, is
a line at the left edge that names its source and no player.

**Why.** A line is indented under the line that caused it. When no player
chose it, it ends with the rule that did:

| The line says | The rule |
|---|---|
| lethal damage | A creature with damage at least its toughness dies. |
| toughness 0 | A creature with toughness 0 or less dies. |
| loyalty 0 | A planeswalker with no loyalty dies. |
| legend rule | Of two legendary permanents with one name under one player's control, one stays. |
| Aura had nothing to enchant | An Aura attached to nothing legal goes to the graveyard. |
| 0 life | A player at 0 life or less loses. |
| drew from an empty library | A player who drew from an empty library loses. |
| 10 poison counters | A player with 10 or more poison counters loses. |
| illegal targets | Every target of a spell or ability was illegal when it tried to resolve, so it left the stack without resolving. |
| draw step, cleanup | The turn itself did it: the draw for the turn, the discard to hand size. |

The history says why something happened in the game. Why a creature is a 4/4
is answered by [inspecting the card](#playing-on-the-board), which lists where its power and
toughness come from.

On a turn with more than four consequences, each move shows a count ("3
consequences") in place of its indented lines; press it to open them.

#### Looking back

Select "Earth Kingdom Jailer died". Any active walk stops and the board
becomes the board as it was after that line, with what the line is about
raised. The Jailer is gone, and the top bar reads

```
Turn 6 · Heuristic's Lightning Strike · Earth Kingdom Jailer died · lethal damage · Esc for now
```

When a folded spell has consequences under it (like Lightning Strike above),
selecting the cast line shows the spell on the stack with its target lines
before its effects land on the next line; when a folded spell has no
consequences (such as a creature resolving cleanly), selecting it shows the
resolved permanent on the board. Lines that happened at once in the rules (two
creatures dying in one state-based check, a spell's cast and target, a
sweeper's deaths, or multiple effects of a single resolution) share one board.

← and → move the cursor one line at a time when no control has focus. Esc
returns to now, and `?` opens keyboard help. The step bar follows the board
you are looking at. Damage window totals and the result card wait until the
cursor reaches now. The decision in the rail stays live throughout: pressing
one of its buttons or a number key (`1`–`9`) returns to now and commits that
choice. A click on an earlier board, or Space, only returns to now and never
acts. History lines, scrubber ticks, ← →, caption hover and **Replay turn**
always respond directly. Reconnecting or reloading returns the cursor
to now and shows the actual pending decision; turns already told are not
walked again.

**Following recent moves.** Your own moves go straight into History. While
the board shows the opponent's moves, the next choices wait. Press Space
to skip to now without acting. The caption under the board tells each beat
once. A ring and a short tag mark the card that acted or changed. Draw steps
and trigger announcements take no extra time. Select their lines in History
to see those boards.

**Brisk** is the default. A land takes 0.5 s, a spell 1.1 s, a trigger 0.8 s
and an attack 1.2 s. The arrows between the cards show damage dealt
down the lane and back up it. Deaths appear in place. If you lost life or
a permanent, press **Continue** or Space to move on. Otherwise the result
lasts 1.2 s. Resting on the caption pauses playback.

The wider ticks under the caption mark longer beats. Click one to hold the
board there, or choose **Replay turn** to see the turn's beats again. Change
the pace here or in **Settings → Move pace**. **Study** gives each beat 75% more
time. With **Off**, the board stays at now and you can still step through
the turn by hand. Reduced motion skips automatic playback except for combat
results, which appear in place.

**Motion** is the drawn difference between one board stop and the next,
180 ms at most, and never holds a choice:

| Fact | On the board | With reduced motion |
|---|---|---|
| A trigger or activation | Its stack entry leaves from its source card | The entry appears; the line names its source |
| A death | The card goes to its owner's graveyard count; its rule reads on the card as it leaves | The rule reads as a chip where the card was |
| Damage, counters | The number on the card changes ("−3", "+1/+1 · 2") | The same number, without the count |
| A block | The blocker moves beneath its attacker | The blocker appears in the lane |

Every fact is a line of the history whatever the motion setting.

Sentences name a player shortly ("Heuristic drew a card"); the plate and top
bar keep how it decides ("Heuristic · scripted"). A move alone is not
evidence that a spell resolved or a creature died; the lines beneath it are.

#### What is kept

| Situation | What you see |
|---|---|
| Earlier in this page's session | Every line and its board, for the latest 512 boards. Lines that happened at once share one board; lines past one Command's position cap share the nearest later board and say **shared with N later lines**. |
| Before that, or before a reconnect or reload | Every line with its exact card names intact; selecting it raises its subjects on the current board where they still are, and says **Board not kept for this step**. |
| A fresh reload | The latest 256 events of the active match, with their card names intact; an earlier part is labelled unavailable. |
| After the game | Every line and its per-line board, in [Review](#inspect-a-replay). |

In Replay the same history is read from the recording. For a recorded game you
played, the rail holds your full history across the game and selecting any
line jumps to its transition and its per-line board inside that transition (a
recording without kept per-line boards falls back to the transition's board
and says which lines share it; a board patch that cannot be reconstructed says
**Board unavailable for this step**). For a watched bot game, history stays strictly
the selected acting viewer's track before that decision's cursor, and
spectator reveal never adds names to it.

A recording made before moves were recorded as events has no causes: its
history is a flat list of moves and facts in their recorded wording, with no
indentation and no rules. Older recordings without event data say
**Consequences not recorded**; missing events do not mean that nothing
happened.

### Card art

Cards, tokens and copies on the board, in replays and in the deck browser show
their Scryfall art and printed frame details.
When a game starts with open decklists, Academy fetches board art for both
decks and sideboards in the background. With closed decklists it waits until
your view shows a card, so cache timing cannot give away the opponent's list.
Full previews and other images load on demand. The server saves each printing
on disk for later views and launches. The browser never contacts Scryfall.

Face-up objects on the board, in hands, on the stack, in zones, in history
entries (including departed permanents and resolved stack entries) and in
grouped card-arrangement panels (Scry, Surveil, OrderLibrary and PartitionPiles)
resolve art and printed frame color, type line, keywords and power/toughness by
their catalog definition rather than display name alone. Distinct definitions
that share a name — such as a white prowess Monk Token and a red prowess Monk
Token, the different Beast Tokens, or a card and token both named Ajani's
Pridemate — each show their own Scryfall art and colored frame, including when
you inspect a departed token in History or arrange an Ajani's Pridemate card
while scrying. Revealed deck cards, declared companions, and offered sideboard
cards (such as Lessons in a Learn tray or sideboard picks for Living Wish)
resolve among cards rather than tokens. On the board and in History (including after it leaves the board), a copy
whose own name replaces the copied card's name — such as **Chameleon, Master of
Disguise** copying **Gray Ogre** — keeps art for its own name while showing the
copied definition's printed face (cost, type line, power and toughness).

| Setting | Default | Meaning |
|---|---|---|
| `ACADEMY_CARD_ART` | on | `off` serves no art and makes no network request |
| `ACADEMY_CARD_ART_DIR` | `$XDG_CACHE_HOME/managym/card-art`, else `~/.cache/managym/card-art` | Where images and credits are kept |

```bash
ACADEMY_CARD_ART=off uv run --no-project managym academy
```

A card is drawn with Academy's own procedural treatment until its image
arrives, and keeps it when there is none: with art off, without a network
connection, on face-down permanents, for the few objects that have no printing
(back faces and unprinted tokens), for ambiguous names in older recordings
without definition keys, and for coalesced history entries that group distinct
definitions under one display name. After a failed download, the next view
can retry in five seconds. Face-down permanents make no image request.

Open **Card art credits** in the Board's **Settings → View** or on the setup
screen to load the artist and source for each printing shown, even when two
tokens share a display name. The first lookup can take a few seconds.
Academy spaces credit requests 100 ms apart and downloads up to four images
at once from the separate file service, following
[Scryfall's rate limits](https://scryfall.com/docs/api/rate-limits).
The package contains no card images. You can safely delete the cache directory.

### Inspect a replay

A recording opens on the same board as live play, read-only. Open **History**
(`/games`), choose a game, and press **Replay** (`/replay?trace=<id>`). Human
games (finished or unfinished), watched bot games, imported training or
evaluation games, and MTG Arena logs all use these controls. Expand **Open a
recorded game file** in **History** to open a `.json`, `.jsonl`, `.log`, or
`.gz` file. For an Arena log, select `cards.json` when needed and click
**Open Arena log**. At the end of a game you played, **Review this game** on the
result card opens it from the first position. Bare `/replay` redirects to
`/games`.

After a game ends, open **Review sheet** and expand **Decklists** below
**This game**. Switch between **Yours** and **Manabot’s** to see the original
main decks and sideboards. **Copy list** copies the selected list as Arena
text. **Save to My decks** keeps it in this browser so you can play with the
same cards again, even for a deck dealt from a pool.

Every game you start is recorded as you play. **History** (`/games`) lists
every game in `traces_dir`, newest first, with search, **Open a recorded game
file**, and filters for pairing (**Human vs Bot**, **Bot vs Bot**), status
(**In progress**, **Completed**, **Stopped**), bot, deck and date. Player 1 is
always on the play; the human seat is recorded as **You**. Every row has
**Replay**, and every unfinished played game also has **Resume** (`/?game=<id>`).
Played games show their turns, duration, recorded steps, and how many of your
choices were made with [analysis shown](#analysis-while-you-play). A trained
bot appears under its [short name and digest](#how-a-trained-opponent-is-named).
You can also [launch a replay directly](#open-a-replay-directly) from the
command line.

#### Follow the timeline

| Position | What the board shows |
|---|---|
| Choice | The chooser's recorded board and every legal offer, on its card (whether the chooser sits at the bottom or the top) and in the rail's numbered list, read-only; off-board offers such as Lessons sit in a board-level tray with their probabilities. The played offer is marked ✓; where the policy was recorded, each offer's probability is on its card and row, with the value, update and any search detail beside the prompt ("not retained" where nothing was recorded). |
| Consequences | The board after the action, with what it did, and why, in the rail's history; selecting a line inside the transition shows its per-line board. In a game you played this is your own view, your hand included, whoever acts next. |
| Result or latest state | The final board under a result card, or the latest retained state of an unfinished recording. An unfinished or stopped recording has no invented winner, and one opened from a file says why and where it stops. |

The transport bar sits where live play has your hand's input:

| Control | Key | Result |
|---|---|---|
| **Previous** / **Next** | ← / → | One position back or on |
| ⇤ / ⇥ | Shift+← / Shift+→ | The previous or next recorded choice |
| Key moments | `[` / `]` | The previous or next key moment in game order, even when the review sheet is sorted by **Largest** |
| **Play** / **Pause** | Space | Advance a position per beat, at 1×, 2×, 4× or 16× |
| Scrubber | arrows when focused | Any position; turns are ticked and choices marked under it |
| | Home / End | The first or last position |

Opened from its toggle in the bottom bar, the **Decisions** strip takes its own
row under the board, never over a hand (closed with **×** or `Esc`): each choice is a
tick, coloured by whose it was, or a point on that chooser's value line where
a value was recorded; turns are ruled and numbered. Click it to jump. It starts
folded in both Replay and live play so the board and hand stay unobstructed;
positions from before a reload open only in Review after the game. A line of the rail's
history jumps to its transition position and per-line board, with what it is
about raised; in Review each move is numbered by turn in its gutter, with the
whole move in its tooltip, and the history takes the rail's remaining height.
The rail draws the stack only while something is on it in Review, and the
answers only in the choices list. Keys never act while you type in a field.

The replay address keeps the position, the perspective and the information
view. Reloading restores them, with a saved position in this tab as a
fallback. A position that is no longer available is explained so you can
select another.

#### Perspective

Start a **Watch Bot vs Bot** game (or open an imported training or evaluation
game) and step through it with →: Seat 1 stays at the bottom, Seat 2 stays at
the top, and **Show both hands** starts on across every choice, consequences
board and the final result. The halves never swap and the top hand never closes
between a choice and what followed it.

On recordings (Watch, Review and **See its line**), both hands sit as upright
1:1 card ribbons bleeding along the top and bottom edges of a fixed two-half
battlefield, tucked to their name bars until asked for. Live Play draws the
same ribbons, with your own hand out all the
time in depth the battlefield keeps clear under your lands. On a recording,
whichever seat is making the current choice shows
**Choosing…** and an accent bar on its plate, and its hand ribbon glides into
full view with its legal offers and recorded policy probabilities directly on
those cards — staying extended through that choice's consequences until the
other seat acts. The waiting seat's ribbon stays tucked along its edge showing
each card's name bar: hover or focus any face-up tucked card to glide that card
alone out and open Inspect without moving neighbouring cards or the
battlefield. **Show hand / Tuck hand** on a plate acts on that seat's hand
alone: a hand you show stays out as you step until you tuck it, and the
choosing seat's hand can be tucked to read the lands under it until you step
to another position, even when policy percentages sit on its cards (the rail
lists every one). At
game over neither ribbon is extended, and each plate shows its own.

The **Perspective** control in the top bar chooses who sits at the bottom:
fixed seats (**Seat 1 at the bottom** is the default for Watch and imported
games; your seat is the default for an unswapped game you played), or **Follow the
chooser** (`near=chooser`, the default for played games where you swapped sides
mid-game), which turns each choice and its consequences to the
choosing seat. Turning the board never reveals a hand or changes the recorded
policy inputs.

**Show both hands** starts checked in Watch and imported games unless
`view=acting` or a saved preference turns it off. Unchecking it switches to the
acting view, showing only what the acting seat could see — with the other
seat's hidden cards drawn as backs and any rules-revealed cards face-up. A
single-viewer MTG Arena log stays oriented to the seat that recorded it and
hides **Show both hands**; a broadcast Arena log with both hands defaults to
Seat 1 at the bottom and shows the toggle. Older
Watch recordings saved before final opponent hands were captured fall back to
the acting view at the last position and hide the checkbox there. For a game
you played, **Show both hands** appears only once the game finishes
(`game_over`) and is never offered on an unfinished played game (even if it was
played with open hands) or on a closed-decklist Pitfight battle. Showing both hands never enriches the bot's recorded
evidence or acting-view history.

**Settings** holds the recording's kind and status, each seat's identity
(policy ID, runner, provenance), **Refresh saved head**, analysis controls, and
game numbers.

A live decision already being produced may finish saving while you read; your
selected board stays put. A pending Search timeout is retained across reload
and shown with its message. At the live edge, **Retry search** explicitly
retries that decision; browsing saved positions never retries it.

#### Analysis

An analysis reads a played game against a policy: at each of your decisions
with more than one legal action, what that policy would have done in your
seat. If you [swapped sides mid-game](#swapping-sides-mid-game), it reads all
of your deliberate decisions across both seats, and **See its line** and
**Play on from here** act from the seat you piloted at that decision. Academy
replays the game with the policy in your seat; it sees only what your seat saw,
and the game follows the moves you made. Opening Replay on a finished played
game starts an analysis automatically when the game has none yet: by your
opponent's policy when it is a registered trained policy, otherwise by
Academy's recommended policy, the one setup offers first. On an unfinished
played game, analysis runs only when you click **Analyse** (never
automatically). Replay is usable at once; **Analysing 34 of 81** counts up
while the marks fill in.

At one of your choices the heading reads **Analysis by** the policy, and every
legal option carries its probability and the policy's estimate after it, 0 to
100 from your seat. Your choice is labelled **you** and the policy's first
choice **its choice**. An estimate after an option reads the policy at the
next decision: your own when you choose next, otherwise the opponent's in a
world re-dealt from what you knew, never the real hidden cards. With closed
decklists nothing can be re-dealt, so options after which the opponent
chooses have no estimate. If a provider cannot read the position after one
option, only that option loses its after-choice estimate. Manabot reads
every legal offer at the next decision.

Each of your moves in the rail reads **same** when you chose as the policy
would and **differs** otherwise, with a small track of the two estimates on
one 0–100 scale: the filled dot after your choice, the ring after its own.
These are the policy's readings, not grades; a policy weaker than you will
often differ for good reason.

With an analysis, the **Decisions** strip draws the policy's estimate at each
of your decisions on a fixed 0–100 axis with a rule at 50. Its caption names
the measure: **Expected score** for a policy whose values are signed outcomes
(a draw counts half), **Win chance** for one whose values are win logits.
Dots mark where you and the policy chose differently.

**Next key moment**, beside the replay's step buttons, jumps to the next of up
to eight decisions worth a look,
in game order: the five where the policy's first choice had the most
probability over yours, and the three where its estimate moved most by your
next decision. At one of them a line names why, such as **Key moment ·
Differs · 62% on its first choice, 8% on yours** or **Its expected score moved
48 → 71 by your next decision**. A reading that barely moves, as an untrained
policy's does, has none.

Select a **Differs** row in the review sheet and choose **See its line**
below that moment. The same action is available in the rail at any decision
the policy read (finished or unfinished). It plays the policy's first choice
at each of your decisions and your opponent's own choice at theirs, to the end
of the next turn, the end of the game, its length limit, or **until the board
exceeded policy capacity** (keeping every move played up to that point). Decisions
the policy could not read do not offer **See its line**. The board shows each
move from your seat; **Previous** and **Next**, or the arrow keys, step through
it, and **Return to the game**, or Escape, goes back to the decision. The line
is one play-out of the real game's cards. The Hub sample includes a saved
line for each decision. Other games calculate lines on request and discard
them. Your opponent's moves are named once the game is over. In an
unfinished or stopped game they read **Opponent's move**. Priority passes fold
into the move before them.

**Play on from here**, at any of your deliberate decisions of any saved played
game (finished or unfinished, including after a server restart), opens Play
with that game's decks, cards and opponent and replays its moves from SQLite up
to the decision; **Play on** starts it, and from there you choose and the
opponent plays as in any game. It is a new game
in History: Replay names the game it came from and its row in History reads
**played on from another game**. The moves before the decision are not listed
in the new game's live move list; its Replay lists them all. The new game
starts with [Open hands](#open-hands-while-you-play) off, and each move before
the decision keeps the mark it had in the game it came from, so Review counts
only the decisions actually made seeing the bot's hand. If this build no
longer plays the old game the same way, Play says which step differs and
nothing starts. Watched games, imported game files and the opponent's decisions
are read-only in Replay and cannot be forked with **Play on from here**.

**Analyse with…** in **Settings** runs any other registered trained policy; each
run is saved beside the game, and **Shown** switches between them. Analyses
are never part of the game's recording or its exports.

Manabot policies have no permanent cap. Other providers can impose limits.
On an unread decision, Replay shows **Board beyond
Reader's capacity here** and omits the **same** or **differs** mark.

| You see | Why | What to do |
|---|---|---|
| **No analysis yet · Analyse with… in Settings** | Your opponent was Random, Passive, Heuristic or Search, and the recommended policy cannot read these decks, or the game is unfinished. | Choose a policy under **Analyse with…** (or click **Analyse**). |
| **No analysis: no registered policy can read this game** | This server has no trained policy for these decks. | [Register a policy](#trained-opponents-and-other-bots), then restart Academy. |
| **Read 74 of 81 decisions (7 beyond this policy's board capacity)** | Those boards exceeded a stateless policy's fixed observation limit. They are kept as unread; later in-capacity decisions still read. | Read the rest of the game as usual, or run **Analyse with…** with a Manabot policy. |
| **Analysis stopped after 12 of 81 decisions**, with a reason | The policy failed there, a recurrent policy hit its board capacity, the game stopped replaying as recorded, or Academy restarted. Earlier decisions keep their readings. | **Analyse again** (or choose a stateless policy with more capacity if capacity was reached). |
| A line naming another build | A deck card is missing, a referenced card or rules behavior changed, or a digest-less game came from another card set and cannot be replayed here. | Open it with that build. |

A policy with Search is not offered: Search plays out from the real hidden
cards. One analysis runs per game at a time; an unfinished or stopped game is
analysed up to its latest recorded position.

#### Analysis while you play

**Show analysis**, in the top bar's Settings during your game (the bar then
shows an **Analysis on** chip that turns it off), reads your
decisions as you play. It is off at the start of every game. Turned on, it
reads with your opponent's policy when that is a registered trained policy,
otherwise with Academy's recommended policy; with more than one, a menu
beside the switch changes it. The reading is the same as Review's: the
heading reads **Analysis by** the policy, and each option on its card and row
carries the policy's probability and its estimate after it. Nothing is
chosen, raised or reordered for you, and no key plays the policy's choice.

While it is on, the Decisions strip (closed until you open it from the bottom bar) draws the policy's
estimate from your seat at each of your decisions this game, those made
before you turned it on included (read after the fact, so they mark nothing), on Review's
fixed 0–100 axis; hovering it names the nearest point by the move before it
and its score. The line keeps its points when you turn analysis off and on
again, and starts over if you switch to another policy.

Academy first replays the game so far with the policy in your seat, which takes
a few seconds, then reads each new decision once its board is on the table.
The board never waits for a reading: it arrives in its own message after the
decision, and a choice you make before it arrives reads as made without it.

Each choice you commit after its reading reached you is saved as made with
analysis shown. Replay marks that move **analysis shown**, **This game**
counts them, and **History** shows them on the game's row.
Turning **Show analysis** off stops the marking from your next decision; it
never unmarks a choice. If you [swap sides mid-game](#swapping-sides-mid-game)
while it is on, analysis follows you to your new seat and earlier choices keep
their marks. A game you play without it saves exactly as before.

| You see | Why | What to do |
|---|---|---|
| **No registered policy can read this game** under the switch | This server has no trained policy for these decks. | [Register a policy](#trained-opponents-and-other-bots), then restart Academy. |
| **Board beyond Reader's capacity here**, with no probabilities | This board exceeded a stateless policy's fixed observation limit. Your game goes on, and this choice is not marked **analysis shown**. | Keep playing (readings resume once the board fits again), or pick a Manabot policy in **Read by**. |
| A reason under the switch, and no probabilities | The policy failed, a recurrent policy hit its board capacity, or the game could not be replayed here. Your game goes on. | Turn the switch off and on to start again, or switch to a Manabot policy if capacity was reached. |

#### Open hands while you play

In **Play vs Bot**, the opponent's hand normally sits along the top edge as a
tucked ribbon of card backs (with any card the rules revealed shown face-up
among them). Switch **Open hands** on in Play setup, or toggle **Settings →
Analysis → Open hands** (beside **Show analysis**) at any point during a game:
the backs glide smoothly down into the bot's actual cards face-up without
shifting the battlefield, and an **Open hands ×** chip appears in the top bar.
Click the chip or switch **Open hands** off to glide them back into card backs
(keeping any rules-revealed cards face-up).

The face-up hand is out in full and lies over the middle of the opponent's back
row. While **Open hands** is on, the **Hand** line on the opponent's plate is a
**Tuck hand / Show hand** button: tuck the hand back to its cards' name bars
to see the whole land row under it (hover or focus a tucked card to bring
that card alone out), and show it again when you want the whole cards. It stays
tucked until you show it or turn **Open hands** off; turned on again, the hand
comes out in full. Nothing on the battlefield moves either way.

- **Works with closed decklists.** Open hands is available in both open- and
  closed-decklist Play games (including the default TLA Trophies setup). It
  sends only the bot's current hand to your live board; canonical frames,
  `frame_hash`, viewer trace exports and the bot's own observation stay
  strictly blind, so nothing about the bot's decisions or replay identity
  changes.
- **History and beat playback.** While the board is walking through recent
  moves or you are looking back at an earlier line in **History**, the top
  ribbon shows that historical board's own opponent hand (backs plus any
  rules-revealed cards) rather than running ahead to show cards before they
  were drawn or cast. Returning to now restores the live open hand.
- **Resume, rematch and game over.** Toggling **Open hands** during an active
  game saves it on the game's configuration, so reloading, reconnecting,
  resuming from **History**, **Rematch** and **Swap sides** keep the setting as
  you last left it. **Play again** and **Play on from here** start a new game
  with it off. After game over, **Settings →
  Analysis** holds only **Open hands**: toggling it lets you peek at the bot's
  remaining hand without changing the finished game's saved configuration.
- **Counted in Review.** Every deliberate decision you commit while **Open
  hands** is on is recorded on that decision, and Review's **Settings → This
  game** reports **Played with open hands: N decisions** beside **Chosen with
  analysis shown**. **History** rows do not show this count. Opening an
  unfinished played game in Review still hides the opponent's hand regardless
  of whether **Open hands** was on.

#### The game in numbers

The result card of a game you played ends with one line of its numbers, such as
**9 turns · you cast 6 spells and attacked 4 times; Reader cast 3 and attacked
2 times**. In Review, **This game** in **Settings** gives turns, whether you were on
the play or the draw (noting starting and final order when a mid-game swap
changed it) and how long the game took, and a table of both seats (in a game
where you swapped sides mid-game, each column counts that native seat across the
whole game, labelled by native seat, deck and who finished in it):

| Count | What it counts |
|---|---|
| Lands played | Your decisions that played a land. |
| Spells cast | Cards you cast. Copies of a spell are never cast and do not count. |
| Attacks | Your decisions that declared an attacker. |
| Cards drawn | Cards drawn from your library after the opening hand. |
| Damage dealt | Damage your sources dealt to your opponent. |
| Damage taken | Damage dealt to you by any source, your own included. |

With an analysis shown, **This game** also reads **Decisions with a choice: 20 ·
chose as Reader would: 8 of 20**, where the policy's first choice was yours,
and (for games without a mid-game swap) the policy's estimate from your seat at
the start, at its highest and at the end. A game with choices made while [analysis was
shown](#analysis-while-you-play) reads **Chosen with analysis shown: 3
decisions**, and one with choices made while [Open
hands](#open-hands-while-you-play) was on reads **Played with open hands: 4
decisions**. An unfinished or stopped game is counted up to its latest recorded
step, and the cached counts clear automatically when a resumed game appends new
moves so the next read recounts fresh numbers. An older game is counted the
first time you open it. A game recorded by another build has no counts.

#### Continue a live Watch

Open Play setup (`/`), switch to **Watch Bot vs Bot** (or launch with
`managym academy watch --player X --player Y`), select both seats, decks and a
seed, then press **Start**. Each seat uses the same player menu as Play's
**Opponent**. A managym-only install offers Random and Search; manabot adds
Greedy, Heuristic and trained checkpoints. The game opens in **Replay**
(`/replay?trace=<id>`) and is saved in **History**.

Browsing earlier positions reads the recording. At the latest position of a live
Watch, **Continue** requests the next bot decision; **Play** can keep producing
and presenting decisions from there. The status distinguishes reading saved
data, producing a decision, waiting, finished and stopped. Imported and
completed recordings only play saved data and never run a policy.

If production fails, the recorded choice remains available. After a lost reply,
refresh the saved latest state before explicitly retrying; the action may already
have been recorded. Reloading the page recovers a live Watch while its server
state is still in memory. After a server restart or 15-minute idle eviction,
the saved Watch recording remains readable in Replay, though live Watch
production cannot be resumed.

#### Older recordings

Replay shows the boards an older recording retained. To resume a SQLite
game saved with `canonical_replay`, use Academy 0.3.4. Resuming and making a
move there saves the game in the compact format that 0.4.0 can resume.
Legacy JSON traces stay read-only. If a bookmarked decision is unavailable,
select a saved position in Replay. Replay marks missing offers, consequences
and policy outputs as unavailable. Reading an existing
recording needs no original checkpoint or policy provider. Import verification
and live continuation have their own prerequisites below.

A game you played is also played again from its seed, decks and actions as you
step through it, which gives your own view at every position and both hands
after the game. Played games record `state_digest()` per step and at the end of
each save, so they continue to replay across unrelated card additions and verify each
step's digest, action, and final result. Review also compares the saved boards
when the card catalog matches. A changed catalog can shift the IDs in those
boards even when the game plays the same way. If a referenced card, token, rules
behavior, or state-hash encoding changes, Review switches to the stored boards
at the first difference. It uses the stored boards throughout when the catalog
differs and any of the game's steps predate digest recording. A line says how
far your own view was replayed and which build recorded the game.

Games are stored in `play.sqlite` under the traces directory, which defaults
to `academy/traces` in the directory you launched from. Launch from the same
directory, or pass the same `--traces-dir`, to see earlier games. The file
holds private deal seeds; keep it private.

### Watch a game from an evaluation

1. Find the evaluation's recorded games, `games/<cell-id>.jsonl` under its
   output directory. Copy or download that artifact locally if the evaluation
   ran remotely. Use the games file rather than the evaluation's metrics or
   summary file.
2. Open one from the command line with
   `uv run --no-project managym academy replay <file> --game <n>`
   ([Open a replay directly](#open-a-replay-directly)) and skip to step 4, or
   launch `uv run --no-project managym academy`, open **History**
   (`http://127.0.0.1:8000/games`) and use **Open a game file**.
3. If it contains several games, select a **Recorded game** and click
   **Open selected game**. A single game opens automatically.
4. Use **Next**, **Previous**, or **Play** to follow choices, consequences and
   the result ([replay controls](#inspect-a-replay)). Academy re-executes the
   game and checks its state digests. The engine reconstructs built-in choices,
   including those played by the heuristic in vector trophy runs. Each
   choice shows the acting seat's legal offers. Search outputs appear where
   the evaluation recorded them. Other outputs are marked **not retained**.

This needs only `managym`. Replaying does not require the original checkpoint.
A record whose deck cards are missing, or a digest-less record from another
card catalog, must be opened with the build that recorded it, which the refusal
names; a digest-bearing record whose referenced cards or rules changed stops at
the first differing decision naming both builds. Academy keeps the source file
as written.

Evaluation runs recorded before this format use command traces
(`traces/<cell-id>.commands.jsonl.gz`) instead. They open through the same
command and file picker, verified by manabot. Traces from the retired S1–S5
checkpoint scenarios require the manabot build that recorded them. Stop any
running Academy server and install manabot into the same environment, at the
matching release version:

```bash
uv pip install --python .venv/bin/python --only-binary :all: --torch-backend cpu manabot
```

### Trained opponents and other bots

Passive, Random and Search need only the engine. Everything that runs a
trained policy comes from manabot. Install it into the same environment and
restart Academy:

```bash
uv pip install manabot
```

manabot brings Torch with it; see
[training installation](development.md#install) to choose a CPU or CUDA build.
`managym` and `manabot` release together and must be the same version. Academy
finds manabot through its installed entry point, with no setting to change.
It adds:

- **Registered policy** in Play's Opponent menu and in both Watch seats
  ([Play and watch a trained checkpoint](#play-and-watch-a-trained-checkpoint)).
- **Greedy** and **Heuristic** registered policies.
- Verification of earlier evaluation command traces and exported training
  games in **Open a game file**. Games recorded by managym open without it.

Independent Python policies work without manabot. A saved game that was played
against a checkpoint still replays without its provider; continuing it needs
the original admitted policy. Recorded policy and search evidence comes from
the saved game and works in installed Academy; missing outputs stay unavailable.
The live board does not load example analysis from a repository checkout.

#### How a trained opponent is named

Academy shows the first and last parts of a long checkpoint name, followed by
its identity's first ten characters. For example, `run/checkpoints/step_8`
appears as `run/…/step_8 · 7ac5d442da`. The human seat is recorded as **You**.

The same compact identity appears on the board, in History, Replay and Watch.
Open **status** on the player's bar with a mouse or Tab and Enter to
read the full recorded name, identity, producer and available provenance.
Registered policies also retain the runner, artifact digests and configuration.
Their **Policy ID** binds that whole execution; historical checkpoint identities
remain the checkpoint file's SHA-256. A runner change creates a different recorded
player even with the same checkpoint. Artifact digests remain available separately
for grouping recordings by weights. Missing provenance stays absent.

Shortening is display only. Recordings, exported games and filter links keep
the full name and identity. Search **History** by either, or filter with the
**Bot** filter.

### Play and watch a trained checkpoint

Register a baseline checkpoint using a saved specification, `challenger.json`:

```json
{"provider": "manabot", "artifact": "/models/self-play-raw.safetensors", "config": {}}
```

```bash
uv run --no-project managym academy opponents --policy challenger.json
uv run --no-project managym academy --policy challenger.json watch \
    --player challenger --player random
```

The Manabot provider opens `.safetensors` checkpoints in Play, Watch, Search
and Analysis on Torch and, on Apple Silicon, MLX. It supports both
`card_frames` settings and the `transformer`, `gru` and `separate-gru` program
encoders. The policy scores every offered action in live play and search
rollouts. Checkpoints must predict `signed_outcome` and work without belief
inputs. Use v0.3.4 for v11 checkpoints.

```bash
uv run --no-project managym academy --policy challenger.json play \
    --opponent challenger --search '{"rollouts":64,"depth":12}'
```

`opponents` lists the status of built-in, discovered, and explicitly registered
policies without starting Academy. Add `--json` for the full catalog or
`--no-discover` to skip ambient policy discovery. You can repeat `--policy`
and pass it before or after `opponents`.

Play opens at setup in **Watch Bot vs Bot** mode with both seats selected.
Choose decks and press **Start**.
Either seat can use a registered policy. **Registered policy** and **Policy**
use the same direct selection in Play and Watch; provider and runner details
remain available as provenance. They preserve an
unavailable selection rather than substituting a newer model. Keyboard navigation
uses the browser's select controls.

For local discovery, set `MANABOT_RUNS_DIR` to a runs directory or
`ACADEMY_PLAY_CHECKPOINTS` to a list of files or directories separated by
the platform path separator. To include an Etude run, point one of these
at its output directory. Setting `ETUDE_HOME` alone leaves those runs out
of the catalog. The Python example below supplies a directory directly.

```python
from managym.academy.launch import serve
from managym.policy import PolicySource, PolicySpec

with serve(
    port=0,
    policies={"challenger": PolicySpec("manabot", "/models/self-play-raw.safetensors")},
    sources=[PolicySource("manabot", {"runs_dir": "runs/elemental-a"})],
) as academy:
    print(academy.watch(players=("challenger", "random")).url)
    academy.wait()
```

Run, stage, raw/EMA, updates and transitions come from the run's `run.json`,
joined to the exact artifact digest. Missing counts say **not recorded**;
filenames never supply training counts. An incompatible checkpoint stays listed with the loader’s refusal reason. A selected policy is checked against the setup before Start in Play and Watch;
a mismatch shows the provider’s reason beside the picker. Start checks again,
so changed artifacts and setups are still refused precisely. If the checkpoint recorded exact decks, Academy lists them as **Bound decks**. Registered launch aliases appear
alongside provider-authored names in setup and recorded player identities (unless
they match the name ignoring case), so
configurations of the same artifact can have recognizable labels. A refused
Play launch keeps its selected policy and decks for an explicit retry.
Imported decks work when the provider admits them.

For a local fine-tuned Qwen saved with its tokenizer and safetensors weights:

```json
{"provider": "qwen", "artifact": "/models/qwen-finetuned", "config": {"device": "cpu", "precision": "float32", "max_new_tokens": 32, "seconds": 30}}
```

The Qwen provider needs manabot's optional LLM dependencies (`uv pip install
'manabot[llm]'`). It reads local files only, pins model and tokenizer bytes,
and uses the complete native text decision. It returns a single legal action;
probabilities and a critic stay absent. Invalid or late output leaves the
pending decision intact. Qwen does not support Search. A provider's
`supports_search` defaults false; a true flag alone is no search admission.
Search-capable policies can use the shared composition below.

#### Search

Choose a registered policy, then select **Quick** (16 rollouts per searched
legal offer) or **Thorough** (128 per offer) in its **Search** control. The
total rollouts per decision equal the completed worlds multiplied by the number
of searched offers. With four searched offers, Quick runs 64 rollouts and
Thorough runs 512. Both presets use depth 12, alpha 0.02, beta 0.02, a prior
floor of 0.01 and a 30-second ceiling ([beta sweep](../experiments/reports/search_beta_and_heuristic.md)). **Custom** lets you choose rollouts per searched
offer or a target per decision, and set depth, prior floor, alpha and beta.
Search rounds a decision target up to try every searched offer in the same
number of worlds. A target of 1,000 with three searched offers runs 1,002
rollouts across 334 worlds.
The control works for the Play opponent and either Watch seat. While a decision
is pending, the board shows elapsed waiting time. Reload
preserves the configuration. [Hosted policy measurements](../experiments/reports/search_sweep.md)

| Setting | Default | Range |
|---|---|---|
| Rollouts per searched offer (`worlds`) | 1 | 1–1024 |
| Target rollouts per decision (`rollouts`) | — | Positive integer, instead of `worlds` |
| Depth, including the root choice | 1 | 1–40 |
| Prior floor (`prior_floor`) | 0.01 | 0–1 |
| Decision ceiling | 30 seconds | Greater than zero, at most 30 seconds |

**Uniform belief (physical deal)** samples unseen cards with copy counts and
public knowledge. Three unseen copies of one card and one of another give a
hidden card a three-in-four chance of being the first. It ignores behavioral
history; it does not mean uniform actions or uniform distinct hands. Native
sampling preserves the bot's information and full legal choices. Retained belief
identity `managym.determinize/physical-deal/v2` names native determinization,
including foretold slots and rejection against retained selection commitments;
it is distinct from the historical `physical-compatible-hand/v1` sampler.

At the root, search evaluates the base policy once. It keeps the highest-prior
action and prunes other actions below the configured prior floor. If one action remains,
search plays it immediately with zero rollouts. Otherwise, every sampled world is
tried under each searched root action in parallel through `managym.VectorEnv`,
with one batched policy-and-value forward per ply. Both rollout seats use that
base evaluator from their own views. Finished branches use the actual result;
cutoffs use the declared signed expected-outcome value. The shared regularized
mirror update (`managym.search.regularized_update`) shifts the decision
distribution without training weights. Exact base zeros and pruned actions keep
exact zero probability in the restricted simplex without synthesizing a rollout
value. Action priors come from the selected policy, not the uniform hidden-world
belief. The update also uses a uniform action reference for regularization; this
is separate from the policy prior. The regularization defaults remain alpha 0.02
and beta 1.

When the budget exceeds 16 worlds, search completes a 16-world probe first and
then refines with the remaining worlds. Replay shows the last completed
stage's total rollouts, worlds, and how many native legal offers it searched.
If the ceiling expires **after**
the probe finishes, Academy uses the probe. In local Play and Watch, if it expires **before** the first
stage finishes, the pending decision remains on the board with **Retry search**.
Only an explicit retry tries it again; reconnecting or changing
priority stops does not. The retry checks the match and revision. Other search
failures report their reason without substituting another policy.

Search requires open decklists, complete legal-action probabilities, a compatible
signed-outcome or W/D/L value evaluator, and a batched current-view evaluator
that depends only on the current view. Manabot reads every legal offer at
each ply. Recurrent, belief-input, non-`signed_outcome`, and
action-only policies still play and Watch, with search unavailable and a reason.
Qwen v1 does not support search.
No missing capability is replaced by a synthetic distribution, terminal rollout,
or raw-policy fallback. The locked `./scripts/play` environment includes MLX
on Apple Silicon. See [Manabot's backend defaults](../manabot/README.md#local-update-search).

Watch shows **Raw policy**, **Search values** and **Updated policy**, alongside
belief, budget, elapsed/ceiling seconds, rollouts, regularization, the exact
hexadecimal seed and receipt digest. Retained search evidence records the
loaded evaluator identity and the searched
action set, so Watch labels pruned actions as **not searched** rather than
leaving them indistinguishable from zero-prior choices. The full receipt is not
retained and no verifier ships; recomputing its digest requires the same
provider, position and seed. A completed Play replay offers **Inspect bot
search** for the same retained evidence. The human opponent's live view and
viewer export do not contain these outputs. Sampled hands and private branch
audits are not stored in the summary. Replay needs no provider or new inference.
Raw, searched and differently budgeted configurations have distinct recorded
player identities, binding the base provider, artifacts, runner and configuration.

Python and the CLI accept the same explicit settings:

```python
from managym.academy.launch import serve
from managym.search import SearchConfig
from managym.policy import PolicySpec

with serve(policies={"challenger": PolicySpec("manabot", "/models/self-play-raw.safetensors")}) as academy:
    search = SearchConfig(worlds=64, depth=12)
    print(academy.new_game(opponent="challenger", search=search).url)
    print(academy.watch(players=("challenger", "random"), search=(search, None)).url)
    academy.wait()
```

```bash
uv run --no-project managym academy --policy challenger.json play \
    --opponent challenger --search '{"worlds":64,"depth":12}'
uv run --no-project managym academy --policy challenger.json watch \
    --player challenger --player random --search '[{"worlds":64,"depth":12},null]'
```

Search is the only name in the browser, Python and the CLI. Recordings store
its summary under the serialized key `mirror`, and its error codes and receipt
schema names keep that spelling, so saved games stay readable. `managym.search`
holds the configuration, the shared batched rollout loop (`rollout_values`), the
summary and the magnetic mirror update (`regularized_update`).

The default `SearchConfig()` budget tries each searched root action in one
sampled world and uses the value evaluator immediately after that action.
Set `worlds` or `rollouts` and increase `depth` for deeper search. Set
`prior_floor=0` to keep every offer with positive prior. Saved configurations
that specify `worlds` keep that budget, and an omitted prior floor reads as 0.01.
Even a small budget can time out before the probe finishes with a
slow provider or many legal choices. More search work does not by itself
establish stronger play.

#### Independent Python policies

Implement the framework-free contracts in `managym.policy`. A factory exposes
`describe() -> PolicyDescriptor`, `admit(setup)` and
`load(*, seat, seed) -> PolicySession`. Pass it directly as
`serve(policies={"my-bot": factory})`. Installed providers may also register
in the `managym.bots` entry-point group and implement `policy(spec)` plus
optional `DiscoveringPolicyProvider.discover(config | None)` returning factories.
The entry point names a provider object, not its class:

```toml
[project.entry-points."managym.bots"]
my-bot = "my_bot:provider"   # provider = Provider() in my_bot/__init__.py
```

A saved specification's `"provider"` is that entry-point name.
`None` means the provider's ambient configuration, called once at server start;
explicit `sources=` are additional discovery calls. Multiple providers coexist.
Academy does not import a training framework or know their artifact layouts.

A session implements `observe(view)`, `choose(view)` and `close()`. The shared
runner calls `observe(view)` once after every committed state transition (after
setup, after each committed Command by either seat, and on terminal `game_over`),
with `view.choices` populated only when this seat is acting and
`view.observation.recent_events` projected for that policy's seat, including
while it waits. See [recent events and hidden-zone moves](engine.md#recent-events-and-hidden-zone-moves).
`choose(view)` proposes an action for the already-observed pending decision and
may be retried without another `observe()` call if a proposal fails or times out;
recurrent policies should update state in `observe()` only (native decision
memory is also populated on `view.observation.decision_memory_json()`).
`PolicyView` carries the observation, seat, complete ordered `choices`, one-use
`binding` and optional native text capture. It contains no live environment. Return
`PolicyDecision(choice=view.choices[index], binding=view.binding)`.
Optional probabilities must cover that entire ordered set and sum to one;
optional `ValueEstimate` declares units and viewer seat. Action-only choices
never become synthetic model probabilities. The shared runner validates them
before creating the existing bound Command; stale or illegal outputs commit nothing.
Sessions close on replacement, completion, failed setup and server shutdown.

To enable Search, a non-recurrent policy sets `supports_search=True` on its
`PolicyDescriptor` and implements `SearchPolicySession`: `observation_layout()`
returns a `managym.search.DecisionFormat`. Its `encode(env)` reads the current
chooser, `read(vector, live, action_overflow)` reads live slots in order, and
`concatenate(selections)` combines these rows. The session's
`evaluate(batch: DecisionRows)` returns
`(logits, values)`—a 2D float array of masked legal-action logits (`-inf` for
illegal or padding slots) and a 1D float array of acting-seat `signed_outcome`
values in `[-1, 1]`. Search never calls `fork()` or evaluates branches one by
one; all live worlds and actions share one packed batch per ply.

The descriptor identity pins provider, adapter contract, runner/source, artifacts
and semantic/runtime configuration. Providers author optional `group` (defaults
to the provider name), ordered `PolicyDetail(label, value)` lines and `alias` on
`PolicyDescriptor`. Academy renders these labels and values verbatim; presentation
never changes the Policy ID. Use a stable alias in launch code and saved-spec
examples. When the browser remembers an older selection and exactly one policy
matches its provider, artifacts and config with a different runner, it explains
that change and offers **Reselect**. Nothing is selected automatically. Unknown
or ambiguous old IDs stay unavailable. The browser
selects that opaque identity and never submits an import path or model path.
Recordings retain the complete descriptor and genuine outputs once. Replays
need no policy reload, original checkpoint or installed provider.
Unfinished played games survive browser reload, idle eviction and server
restart as long as the factory or saved specification is registered on the
restarted server. Arbitrary Python objects are never pickled into recordings.
Historical checkpoint recordings remain readable.

### Troubleshooting

A launch that cannot start prints one `ACADEMY_PLAY_ERROR` line with a `code`
and a message, and exits with status 2. From Python the same `code` and
`message` are on the raised `AcademyLaunchError`.

| What you see | Cause and fix |
|---|---|
| `managym: command not found`, or `No module named managym.academy` | The environment holds a `managym` from before Academy was included or the command is running outside the virtual environment. Upgrade with `uv pip install --upgrade 'managym[academy]'`. |
| `ACADEMY_PLAY_ERROR` with code `extra.missing` | `managym` is installed without the server dependencies. Run `uv pip install 'managym[academy]'`. |
| `ACADEMY_PLAY_ERROR` with code `port.in_use` | Another program, often an earlier Academy, holds the port. Stop it, or run `uv run --no-project managym academy --port 8001`. |
| `ACADEMY_PLAY_ERROR` with code `site.missing` | This `managym` was built from source without the browser client, as in a checkout. Use `./scripts/play` from the checkout, or install a released wheel. |
| `deck.unknown` | The value is not a bundled deck. The message lists bundled names; in Python, pass a `pathlib.Path` for a decklist file. |
| `deck.unreadable` | The decklist file cannot be read as UTF-8 text. |
| `deck.rejected` | Native admission refused a decklist. The message gives each seat's issues by line; fix them as you would after **Check decklists**. |
| `setup.invalid` | The combination is not allowed, for example `--opponent search` with `--decklists closed`, or a policy bound to different deck setups. The message says which. |
| `policy.unavailable`, `opponent.unavailable`, `player.unavailable` | The policy or provider is missing, its specification is invalid, or its artifacts cannot run in this engine. The message says which. See [Play and watch a trained checkpoint](#play-and-watch-a-trained-checkpoint). |
| `replay.missing` | No such trace file, and no recording with that id in this traces directory. Check the path (use `pathlib.Path` for files in Python), or pass the `--traces-dir` the game was recorded in. |
| Resume refuses because a policy cannot be loaded | The opponent policy is missing or not registered on this server (for example, restarted without `--policy`). The game stays unfinished in **History**; restart with the policy and click **Resume**, or open **Replay** to inspect what was played. |
| Resume refuses with `no longer plays as recorded at step N` | This engine build contradicts the stored moves. The game is marked `record_diverged` (no winner invented) and stays openable in **Replay**. |
| `replay.unreadable` | The file is not a game file: not JSON, JSONL, an MTG Arena `.log`, or gzip of one, or it holds no game records or MTG Arena game states. Use a run's `games/` directory, a recorded game file, or an Arena log, not a metrics or summary file. |
| `replay.ambiguous` | The file or directory holds several games and none was selected. Select one by index or digest: `--game` in the CLI, or `game=` in Python. |
| `replay.game_unknown` | The selection is past the end of the file, or matches no digest or more than one. A recording id already names one game; omit `--game` (Python `game=`) when opening it. Selection applies only within a file or directory. |
| `replay.needs_manabot` | The file is an evaluation command trace or an exported training game from an earlier release, which manabot verifies. Install it at the same version: `uv pip install --python .venv/bin/python --only-binary :all: --torch-backend cpu manabot`. Games recorded by managym need no manabot. |
| `replay.rejected` | A deck card is missing from this catalog, a digest-less record came from another card catalog, the record mixes decklist disclosure, or it was played without skipping forced decisions. The message says which and names the recording and running builds. |
| `server.running` | (Python) `serve` was called while an Academy from this process is still open. Close it first. |
| `server.closed` | (Python) This Academy has already closed. Call `serve` again. |
| `server.startup` / `server.shutdown` | The server could not start or finish stopping. The message names the failure. |
| Cards show drawn plates instead of art | Check the connection and whether `ACADEMY_CARD_ART=off` is set. Reopen the card after a few seconds to retry. See [Card art](#card-art). |
| No browser window opens | Open the printed `open` address yourself. On a remote machine, forward the port (`ssh -L 8000:127.0.0.1:8000 host`) and use `--no-open`. |
| No policies are listed | Register a Python factory or a saved policy specification; check any provider discovery error shown below the picker. |
| `No trained checkpoints found.` | Register a saved specification with `--policy <spec.json>` or supply provider-owned discovery sources through Python. |
| A checkpoint is listed but disabled | The row gives the loader's reason, such as a different node layout or a v11 checkpoint. See [checkpoint compatibility](observation-and-model.md#what-a-checkpoint-is-bound-to). Use v0.3.4 for v11. |
| A checkpoint shows **not recorded** for its update | No `run.json` in the listed directories records those bytes. List the run directory rather than the file alone. A run that recorded no counts for its checkpoints stays **not recorded**. |
| `The selected opponent checkpoint is unavailable.` | The file was moved or deleted after it was listed. Restore it or choose another; Academy does not pick a replacement. |
| `The selected policy changed; restore the pinned artifact and runner, or restart Academy and explicitly reselect the policy.` | The artifact or runner differs from the pinned Policy ID. Restore the original execution, or restart Academy and deliberately select the new entry. |
| Earlier games are missing from **History** | Academy was launched from another directory. Launch from the original one or pass its `--traces-dir`. |
| `No matching distribution found for managym` | No wheel exists for this Python or platform. See [supported platforms](engine-python.md). |

### From a checkout

Working on Academy itself uses the development launcher, which needs uv, Rust
and Node and serves the client with hot reload:

```bash
./scripts/play                     # install locked dependencies, start backend + frontend; Ctrl-C stops both
./scripts/play --demo learn        # checked prefix into Learn, then ordinary play
uv run uvicorn managym.academy.server:app --port 8000   # development server without the launcher
uv run --extra dev pytest tests/academy/test_server.py -q
```

In a checkout the trained-bot features above are on, because manabot is
installed in the development environment. For a static checkout build, run
`ACADEMY_STATIC_BUILD=1 npm --prefix academy/ui run build`. Academy looks in
`academy/ui/build` when the wheel has no packaged site. Set
`ACADEMY_FRONTEND_BUILD` to choose a different build and serve directory.
`ACADEMY_FRONTEND_DIR` overrides only the served directory. Fly uses it to
serve the SPA from `/app/frontend` independently of the engine wheel.

A checkout shows [card art](#card-art) the same way an installed package
does, from the same cache directory. Tests and CI run with
`ACADEMY_CARD_ART=off` or a seeded `ACADEMY_CARD_ART_DIR` and never contact
Scryfall. Clean-machine and release checks are in
[development.md](development.md).

## Shared decision surface

Academy makes the acting agent's
viewer-safe observations and complete legal action space understandable to a
human. Navigation, grouping and labels may clarify that shared contract; they
must not hide strategic choices, silently select actions, reveal unavailable
information or introduce human-only game semantics. Awkward decisions are
evaluated at the shared observation/action authority, not disguised in the
browser. The invariants that follow:

- **Command binding and stale rejection.** Every Command names the exact offer
  and revision that produced it; a stale or duplicate Command leaves state
  unchanged. Inspecting, filtering or highlighting sends nothing.
- **Pending decisions on reconnect.** A reload or reconnect restores the actual
  pending decision (including mid-payment and trigger-ordering choices) from a
  recovery envelope. A lost response does not undo a submitted choice; **Back**
  cannot refund committed costs or hide revealed information.
- **Forced decisions are never shown.** Academy uses native `skip_trivial`
  like every game runner: a sole legal action, for
  either seat, never reaches a person or policy.
- **Automation stays identifiable.** Priority-stop and F6 automation retain
  their Commands and appear as **Auto** in live and replay logs. Turning on
  **Full control** surfaces every priority window with a real choice. Traces from before native
  skipping keep their recorded forced Auto steps.
- **Replay and fork identity.** Live Play, Watch and Replay use one decision
  renderer. **Play on from here** forks a saved played game by replaying its
  recorded prefix from SQLite through the Command path into a new game with its
  own identity, without holding per-decision engine clones in memory. Imported
  game files get their own Academy identity while retaining the source digest.

## Choice navigation

Academy numbers every choice in the rail and places it on its card, in
live play, Replay and Watch alike; there is no filter. Selecting a
choice sends its original offer through the revision-bound Command path.
Game-indistinguishable copies fold at the engine into one offer with its plain
label (no count suffix): the rail lists one row, and every matching copy on the
board or in hand carries that same offer through its `aliases` and sends its
canonical Command. Distinct objects that happen to share a label (such as a
plain Forest beside an enchanted or targeted one) remain separate offers and
separate rows. Human usability acceptance (ETU-77)
remains open.

[managym/academy/fixtures/choice-navigation-v1.json](../managym/academy/fixtures/choice-navigation-v1.json)
pins actual GameSession positions reached from recorded setups and commands for five
families: `CHOOSE_TARGET`, `DISCARD`, `LEARN`, `DECLARE_BLOCKER` and
`PAY_OR_NOT`. Retained frames store frame-local definition IDs (`0..k` in name
order of each frame's own `definition_names`) and the four
`*-demo-opening-v1.json` fixtures bind match-scoped decision digests, so
adding unrelated cards to the catalog leaves Academy fixtures unchanged.
`tests/academy/test_choice_navigation.py` reconstructs each
prefix and checks offers and stale rejection;
`academy/ui/e2e/choice-navigation.spec.ts` exercises them in the browser. To
play a retained position by hand, stop any `./scripts/play` instance and run
with unused ports:

```bash
ACADEMY_REVIEW_CHOICE=CHOOSE_TARGET ACADEMY_API_PORT=8147 ACADEMY_FRONTEND_PORT=5347 \
  ACADEMY_TRACES_DIR=/tmp/academy-choice-review ACADEMY_PLAY_RECORD_ORIGIN=automated_validation \
  npm --prefix academy/ui run test:e2e -- choice-navigation.spec.ts --headed -g 'live retained'
```

The test pauses with the decision ready; resume the inspector to finish. Use
`ACADEMY_REVIEW_CHOICE=DISCARD` for the cleanup discard. These attempts are
scripted prefixes and do not count as human completions.

## Presentation runtime

The presentation track is the one record of what happened in a game as one
viewer may read it. The rail's history, the move walk
(caption, scrubber and combat lanes), board marks, game-over summary
counts, the live decision strip count, and motion are all views of it; none of
them is a source of game facts, and none can alter or delay the committed frame.

```json
[
  {"seq": 41, "kind": "cast",      "group": 41, "labels": {"objects": {"12:0": "Lightning Strike"}, "object_keys": {"12:0": "ths.lightning_strike"}}},
  {"seq": 42, "kind": "targeted",  "cause": 41, "group": 41, "labels": {"objects": {"19:0": "Earth Kingdom Jailer"}, "object_keys": {"19:0": "tla.earth_kingdom_jailer"}}},
  {"seq": 43, "kind": "resolved",  "cause": 41, "group": 41, "labels": {"stacks": {"7": "Lightning Strike"}, "stack_keys": {"7": "ths.lightning_strike"}}},
  {"seq": 44, "kind": "damage",    "cause": 43, "group": 41, "labels": {"objects": {"19:0": "Earth Kingdom Jailer"}, "object_keys": {"19:0": "tla.earth_kingdom_jailer"}}},
  {"seq": 45, "kind": "died",      "cause": 43, "group": 41, "rule": "lethal_damage", "labels": {"objects": {"19:0": "Earth Kingdom Jailer"}, "object_keys": {"19:0": "tla.earth_kingdom_jailer"}}},
  {"seq": 46, "kind": "triggered", "cause": 45, "group": 41, "labels": {"objects": {"24:0": "Tiger-Seal"}, "object_keys": {"24:0": "tla.tiger_seal"}}}
]
```

(Subjects, revisions, amounts, passes and `caused_by` are omitted here;
`cause`, `rule` and `labels` are optional fields omitted when absent, and
`object_keys`, `stack_keys`, `object_face_keys` and `stack_face_keys` are
omitted when empty.)

| Field | Meaning |
|---|---|
| `seq` | Position on this viewer's track. |
| `kind` | `cast`, `targeted`, `resolved`, `activated`, `triggered`, `ability_resolved`, `countered`, `passed`, `damage`, `destroyed`, `died`, `exiled`, `token_created`, `pt_changed`, `control_changed`, `counters`, `coin_flipped` (`player`, `results: bool[]`; coalesced across multi-flip effects), `turns_skipped` (`player`, `count`, `scheduled`: `true` when scheduled by a replacement, coalesced across repeat loops, and `false` when executed at a turn boundary), `searched`, `looked` (scry, surveil), `sacrificed`, `drew`, `discarded`, `milled` (cards that reached the graveyard during a keyword mill, grouped by player; reveal-and-put effects narrate as `revealed` with no `milled` line), `revealed`, `mill_skipped` (optional mill dropped under CR 701.17b when the library has fewer cards than the mill count; carries no `rule`), `land_played`, `attack_group`, `blocked`, `turn_started`, `lost`, `life` (gained or lost other than by damage; damage to a player is told only as `damage`), `day_night`, `monarch` (`player`), `voted` (`player`, `object`). State-based deaths are told as `died` (with `rule`); spell/ability destruction is told as `destroyed`. |
| `cause` | Optional; omitted when root. The `seq` of the earlier event this one follows from. A move is one of the player-choice kinds (`cast`, `activated`, `land_played`, `attack_group`, `blocked`, `passed`) with no `cause` and no `rule`. |
| `rule` | Optional; omitted when chosen by a player. The state-based, turn-based, or resolution rule (`illegal_targets`) that did it. |
| `labels` | Viewer-safe names and definition keys for the exact objects and stack entries cited by this event. Older recordings may omit them. See **Names and definition keys** below. |
| `group` | The `seq` of the event's root, its move. It is not a turn identifier; `turn_started` events establish turn headings. |
| `caused_by` | The Command that committed the step, or null. A move by the viewer's seat with a null `caused_by` is automation. |
| `from_revision`, `to_revision` | The frame revisions the event lies between. |

**Source.** The engine keeps an optional, boxed presentation sink on `Game`,
beside its statistics and card-capture sinks and under their rule: search
clones omit it, rollback snapshots preserve it, and it is never hashed or
exposed to a policy. Academy turns it on at setup; with it off the read
returns nothing. Every committed `GameEvent` is mirrored into it, and the
engine notes directly what has no event: an activated ability reaching the
stack, an ability resolving or leaving the stack, an optional mill skipped for
a short library, a priority pass, and each
state-based or turn-based action with its rule. Mana abilities are never
noted. During stack resolution the sink holds the resolution as its active
cause and carries it across stabilization until state-based actions finish, so
state-based actions following a resolution or combat damage inherit that cause
beside their `rule`; triggers carry the triggering event (or nothing for
upkeep/delayed triggers). The sink reserves a resolution’s `FactId` before
its children so even silent moves retain their cause across choices. It publishes
the resolution and withheld facts at the first visible consequence, draw or
completion. A failed intervening-if check (CR 603.4) discards the pending
resolution. Simultaneous, death, discard, exile, and graveyard
departure triggers follow the first matching fact with a line for either
viewer. For example, Robot Domination appears under its controller's coalesced
`milled` line. A death uses `sacrificed` in preference to `destroyed` or `died`
because a finished Saga also appears in the death batch. If no match has a
line, the first matching fact becomes the cause. Each viewer's projector
follows untold causes to the nearest visible ancestor, so a return from a
graveyard to hand can lead back to the resolving spell.

One non-destructive native read per viewer returns a step's facts with the
per-event `labels` that viewer may read; a hidden-zone move names no card to
another seat. This is the only place viewer privacy is applied to the track.
A separate `take_presentation_positions()` hands Python the step's cloned
positions and clears the sink after both seats have read it.
`managym/academy/server.py` keeps one `PresentationProjector`
(`managym/academy/presentation.py`) per viewer seat (`0` and `1`); each reads
its own filtered stream, assigns its own monotonic `seq`, resolves each `cause`
to a `seq` on that viewer's track (climbing to the nearest told ancestor, or
omitting it), sets `group` to the root ancestor's `seq`, and attaches `labels`
directly to the event. The projector never diffs observations or boards. The
sink is not observation state: the policy input, the LLM text observation,
learning tokens, state hashes and a recording's replay identity do not include
it.

**Boards.** With the sink enabled, the engine clones a read-only position
(with no sink and no pending decision context) at each whole-state boundary
inside a step where at least one non-pass fact was noted: before and after a
non-pass action, after a stack object resolves, when stabilization begins
(separating combat damage or a turn-based action from the state-based check
after it), after a state-based batch, and after a trigger round reaches the
stack. Priority passes never cut a position. Each fact records the index of the
position cut after it, so lines noted inside one boundary (including multiple
effects of a single resolution) share a board. Python projects each position
for the recorded person's seat through the same `decision_surface_view` used
for frames and chains `boards` patches (`first`, `last`, `patch`) back from the
final frame, deduplicating equal boards. Play and Watch traces retain each transition's
mid-step `boards` patches beside `presentation` (outside replay identity) so
Review and Replay's **Animate** mode walk the same per-beat boards and animations
as live play (rebasing hands cleanly when **Show both hands** is enabled).
In **Animate**, a loss of life or a permanent holds the combat lanes open.
Choose **Continue** in the strip to resume playback.

**Names and definition keys.** Live updates, reconnect `presentation_tail` and
Review use the event’s `objects` and `stacks` names. Each named ID can appear
in at most one corresponding key table, even after the subject leaves play.

- `object_keys` and `stack_keys` supply both art and printed face (`of=key`).
- `object_face_keys` and `stack_face_keys` supply a renamed copy’s printed face.
  Its art follows its displayed name (`of=object`).
- Face-down objects omit all keys. Inspection uses no single key for grouped
  subjects with different definitions.

No reader recovers a name from text
or from a neighbouring frame (frame labels remain only as a fallback for older
recordings); an object the viewer may not name stays unnamed.

**Ordering on the live socket.** Sequence-gate the `FrameUpdate`, commit its
complete `ExperienceFrame`, validate every event against the update's base and
resulting revisions, then append the events to the track. The same event list
is returned live and persisted on the transition's final trace step; Replay
reads it back, and traces without the field replay with no events rather than
inferred ones.

**In the browser.** `board/tell.ts` words an event for every view;
`board/history.ts` turns the track (plus client-local automation notes, such
as a spent browser-only "once" stop) into turns, lines with depth, and board
stops (seq order, indented under a cause that is the nearest line above, an
immediate resolution folded into its cast with the cast board when
consequences follow and the resolved board otherwise, runs of passes folded,
and one stop per kept board in Replay). In Play, `board/beats.ts` selects
and times the live beats from these same lines. One cursor (`selection: { seq: number;
scope: 'stop' | 'line' } | null` plus timer state `walking: boolean`) selects
what the board draws in both live play and Review sub-step inspection: in live
play `null` is now, walks and scrubber ticks select `scope: 'stop'` (keeping
multi-line stops intact when paused) with the caption and scrubber in the bottom
bar, and selecting a history line or pressing ← → selects `scope: 'line'`;
`board/result.ts` and the live decision strip also read the track.
`board/boards.ts` answers `boardAt(seq)` from the frames and per-line boards
this page was sent, up to 512; the server serves no past board to a live
session. Review rebuilds each `consequences` transition's retained `boards`
patches through the same `mergeBoards` / `findBoard` path before orienting and
feeds `cursorSeq` into `Board.svelte`.

**Recovery** commits the complete frame, returns the cursor to now and merges
validated `presentation_tail` events (with each event's `labels` intact) with
same-match in-memory history. The tail brings events and no boards. The server
retains the latest 256 events (`MAX_PRESENTATION_EVENTS`), so a fresh page
labels any unavailable prefix. Sequence gaps are explicit. A malformed track
reports an error without touching the committed frame, and valid retained
history is marked incomplete. A fact the projector does not know fails tests;
in a live session it is dropped with a logged warning.

**Older recordings** have no move events, no `cause`/`rule`, and no per-event
`labels`. Because those fields are optional on `PresentationEvent`, older
recordings validate unchanged. Their moves are worded by
`managym/academy/recording.py`'s `narrate_move`, which remains frozen for that
use alone and is not extended. The `log` field of protocol v1 frames is no
longer filled.

Watch history is the acting viewer's track strictly before that decision's
`presentation_cursor`. Recorded Play review exposes the recorded person's full
track across the game. See
[Reading the history](#reading-the-history) for what a person reads.

## Playing a trained challenger

### Top-level CLI and hosted policies

With `manabot` installed, `managym play` uses closed decklists and the hosted
TLA trophy policy, `w256l12-p6.2026-12-10@u1500-ema` (19.0M parameters).
To search this policy, pass `--decklists open`.

```sh
managym play --opponent manabot --decklists open --search '{"rollouts":64,"depth":12}'
```

For native 64-simulation search, use `search-64`. It opens the decklists and
needs no checkpoint.

```sh
managym play --order draw --deck ur_lessons --opponent search-64
managym play --opponent ./my_bot.py:choose
managym watch --bot1 heuristic --bot2 manabot
```

Manabot's `managym.bots` provider caches `https://policies.manabot.gg/index.json`
for five minutes. The catalog's `default_policy` gets the alias `manabot`.
Other hosted policies appear by ID alongside local checkpoints. On first play,
the provider verifies the download (73 MiB for the default policy) against its
SHA-256 before saving it under `~/.cache/manabot/sha256/`. After this download,
`managym opponents --json` reports compatibility and search support from the
cached checkpoint.

Set `MANABOT_CACHE_DIR` to move the cache or `ACADEMY_POLICIES_URL` to use a
different catalog. With `ACADEMY_HOSTED_POLICIES=0`, Academy skips the hosted
catalog. In the absence of a compatible recommended opponent, it selects
Heuristic, then Random if Heuristic is unavailable. Use `--no-discover` to hide
discovered policies. In a checkout, `./scripts/play` runs the packaged launcher
with the `play-runtime` dependencies.

From Python, pass any `Policy` or plain callable `(obs) -> int | Sequence[float] | PolicyDecision`:

```python
from managym.academy.launch import play, watch

play(opponent=lambda obs: 0, order="draw")
watch(bot1="./my_bot.py:choose", bot2="heuristic")
```

### Other checkpoints

A compatible trained checkpoint is selectable in Play and in either Watch seat
([Play and watch a trained checkpoint](#play-and-watch-a-trained-checkpoint)).
manabot supplies the catalog (`GET /api/opponents`) and reads checkpoints with
its provider-owned loader. The browser sends only an opaque runtime identity: `policy:<id>`
as Play's opponent or in `POST /api/watch/setups/{handle}` `players`. The server re-hashes the
bytes before play, refuses an incompatible or replaced file with the sentence
the menu shows, and records the identity as the trace's `opponent_checkpoint`
in Play and in each seat's recorded player in Watch.

Use `0.3.4` to run v11 checkpoints such as the previous hosted policy,
`tla-trophies-tau-x2-1000`.

Scored candidate evaluation on the selected matchup (`uv run --extra evaluation python -m manabot.eval.head_to_head`) is described in
[evaluation.md](evaluation.md#quick-local-evaluation).

## Attempts and history

`managym/academy/attempts.py` stores games in SQLite at
`$ACADEMY_TRACES_DIR/play.sqlite` (default `academy/traces/`); new traces and
attempt metadata commit in one transaction, and legacy JSON traces remain
read-only. Each game is keyed by its id (`attempts.id`) and saved at start and
at each surfaced revision. Disconnecting, starting another game, 15-minute idle
eviction and server restart do not end a game — only authoritative rules
completion (`game_over`), hitting the consecutive bot-decision limit
(`decision_limit`), or a runtime/divergence error (`record_diverged`) does.
History and Replay name three statuses: `active` (in progress), `completed`
and `stopped`. Existing databases keep legacy `interrupted` rows and legacy
`stopped` rows (`server_restart`, `server_shutdown`, `session_expired`,
`new_game`) readable and resumable without rewriting them; they read as
`active`, and leave legacy tables/columns unread so
an older binary can still open the file.

Fresh databases create `attempts`, `attempt_players` (both seats: public
`player_id`, `kind` human/bot, name, deck, `version` = exact checkpoint digest
for bots; your Play seat is recorded as `"You"`, `human:local`), `analyses`,
and `analysed_decisions`. `deal_seed` is hexadecimal text to keep all 64 bits.
The file holds private seeds and canonical Commands: keep it private and query
it with `sqlite3 -readonly`, never a public endpoint.

`ACADEMY_PLAY_RECORD_ORIGIN` declares provenance: `human_exploratory`,
`automated_validation`, `bot_evaluation` or `training` (default `unknown`). It
is operator-supplied, not detection; never run automated proofs against a
human-labelled server.

Imported Arena logs use the `mtg_arena_log` origin. History shows the recorded
player names and leaves deck labels blank.

`/games` lists every game in `traces_dir`, newest first, with search and
filters for pairing (`human-bot`, `bot-bot`), status (In progress, Completed,
Stopped), bot, deck and date, with filters and cursors in the URL.
`GET /api/traces` returns those summaries newest first (`limit` 1–100, default
50) with `resumable` and `X-Etude-Next-Cursor` pagination, with no player
credential headers and no 403 wall. Every saved game, finished or unfinished,
is readable in Replay.

## Experience proof gate

The release proof drives ordinary UR Lessons versus GW Allies games at 1440×900
and 1280×800, with Random and Search 64, normal and reduced motion. It records
actual browser metadata, per-action samples and distributions in `timing.json`,
plus a Chromium `timeline.json` with layout, style and paint events.

```bash
ACADEMY_STATIC_BUILD=1 npm --prefix academy/ui run build
npm --prefix academy/ui run test:e2e:release -- experience-proof.spec.ts
```

Input acknowledgement is input-to-socket-send. Authority response is input to a
matching newer frame's arrival before parsing, including policy and network time.
The client measurements cover arrival-to-synchronous-listener completion and
arrival-to-second-animation-frame after the matching DOM revision. The latter is
an upper bound on a rendering opportunity, not physical display latency. The
receipt reports misses against 100ms client targets, sample counts and probe
attribution overhead; it does not pretend to measure server-only computation.
Same-origin art requests and cancellations are reported separately. Normal cache
state and a fresh isolated art directory must be identified when comparing runs.

The older [baseline](../academy/ui/e2e/experience-proof-baseline.ts) remains frozen
with its own metric definitions and historical browser/dev-server profile. Its
DOM update-sequence metric was never paint latency. The current proof does not
compare different metrics against those historical numbers. Recovery, stale
Commands, complete choices and Replay equality are covered by the companion
release workflow specs. This is machine evidence, not an expert endurance or
human-enjoyment claim. CI selects the release suite for browser code and the
backend/rules paths it consumes.

History: [choice navigation](https://github.com/loopflowstudio/manabot/blob/a74f31828/docs/choice-navigation.md),
[experience proof](https://github.com/loopflowstudio/manabot/blob/a74f31828/docs/experience-proof.md),
[local trained challenger](https://github.com/loopflowstudio/manabot/blob/a74f31828/docs/local-trained-challenger.md),
[presentation runtime](https://github.com/loopflowstudio/manabot/blob/a74f31828/docs/architecture/presentation-runtime.md).
