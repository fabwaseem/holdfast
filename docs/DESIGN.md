# Holdfast design

A lighthouse keeper's log. The keeper's job is dull on purpose: check the lamp, write down what happened, never write down something that didn't. Holdfast has the same job.

## Principles

1. **Say it in words first.** The largest thing on screen is a plain sentence about the state of the backup. Icons and colour only repeat it.
2. **One lamp.** Lamp yellow means "this is lit": the healthy light, the chosen snapshot, the main action. It is never decoration. If yellow appears more than three times on a screen, something is wrong.
3. **The log doesn't flatter.** Partial backups, locked files and skipped runs get the same careful typesetting as good news.
4. **Water where there was no backup.** Absence is drawn, not hidden.

## Palette

Slate, chalk, one lamp. Dark is a night watch, light is the same page by day. They are tuned separately, not inverted.

| Token | Night | Day | Use |
|---|---|---|---|
| `ground` | `#222e36` | `#dfe5e6` | Window, side list |
| `page` | `#293740` | `#f1f4f3` | Working area |
| `raised` | `#33434d` | `#ffffff` | Menus, dialogs, fields |
| `sunk` | `#1b252c` | `#d2dadc` | Sea, code, tracks |
| `line` | `#435560` | `#bcc7ca` | Rules |
| `chalk` | `#eef1ec` | `#1c2830` | Main text |
| `chalk-dim` | `#b3bfc4` | `#4b5b64` | Secondary text |
| `lamp` | `#f5c842` | `#f2bd2c` | Fill, always with slate text on it |
| `lamp-ink` | `#f5c842` | `#6f5200` | Yellow as text or thin line |
| `port` | `#f39a8b` | `#a02c1b` | Trouble. A ship's red light |

Attention is an unlit lamp: the outline in `lamp-ink`, no fill. States differ by shape as well as colour.

## Type

- **Besley**, a Clarendon. The slab of harbour notices, engine plates and printed logbooks. Status sentence 30/36, page titles 20/26, weight 500. Nowhere else.
- **Atkinson Hyperlegible Next** for everything else. Made so that `0O`, `1lI` can't be confused, which matters in an app that shows passwords and file names. Body 14/20, small 12.5/17. Tabular figures in tables.

No monospace for labels, no all-caps, no eyebrow labels.

## Layout

```
+-----------------------------------------------------------------+
| Holdfast          [ Find a file or command   Ctrl K ]    _ [] x |
+--------------+--------------------------------------------------+
| o Papers     |  Log  Files  Search  Keep rules  Recovery  Setup |
|   2 h ago    |                                                  |
| o Photos     |  (o) Everything is backed up.      [Back up now] |
|   waiting    |      Last backup today at 13:02 ...              |
|              |                                                  |
| + New backup |  ___/\_/^\__      ___/\__/^^\_/\__/\_  |lighthouse|
|              |  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~ |
| Settings     |  24 Dec  13:02  Backed up 1,204 files     12 s   |
|              |  23 Dec  13:00  Backed up, 2 files locked        |
+--------------+--------------------------------------------------+
```

Everything is left aligned. The log is ruled paper with the date in a margin column, not a set of cards.

## Spacing and shape

4 px base. Controls 30 px, rows 32 px, side list 224 px. Radius 3 px on controls, 6 px on dialogs, 0 on panes. Panes are separated by a rule or a change of ground, never by a shadow. Only floating things cast one.

## Motion

120 to 200 ms, ease-out, and only when something changed because of a click or a finished job: the lamp lighting when a backup completes, a panel opening, the light moving to another snapshot when clicked. Moving along the coast with the arrow keys is instant. `prefers-reduced-motion` turns all of it off.

## Messages

News sits in rows of its own between the page and the window's lower edge. The page gets shorter, so nothing is ever covered. Good news leaves after 6 seconds, or 10 with a button, and waits while the pointer or keyboard is on it. Errors stay until dismissed. Three show at most. Paths take one line, lose their middle first, and have a tooltip with all of it.

## Signature: the coastline

History is drawn as land seen from the sea. Left is the first backup, the lighthouse on the right is now.

- Height of the land is how much was backed up.
- Each snapshot is a post on the shore. A full post is complete, a hollow one is missing files.
- A long gap between backups is open water. You can see at a glance when nobody was keeping watch.
- The chosen snapshot carries the lamp. Left and right arrows walk along the shore, Home and End jump to the ends.
- The lighthouse shows today's state: lit, unlit, or red.

The shape is computed from the data and nothing else, so the same history always gives the same coast.

## Rescue

Each damaged file has a small drawing of what is left of it, from beginning to end: a frame with nothing in it, a frame filled halfway, a frame full of checks, or a broken line. The shape says it without colour and without reading. Red is for the damage only. The good version is in bold beside it, because that is the news that matters.

The alarm turns the lighthouse red, and is the only time the yellow button leaves "Back up now".

## Contrast themes

In Windows contrast themes every colour comes from the person's own theme, drawings included. The chosen row gets a frame, since its shade is gone.

## Icon

A lighthouse on a slate headland, one yellow lamp throwing one beam. It stays readable at 16 px because the lamp is a plain square.
