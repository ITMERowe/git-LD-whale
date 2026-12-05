# git-Legally Distinct-whale

A pixel-art whale for your GitHub profile README. It swims laps of a square pond under a game-style battle menu, and everything on screen comes from your GitHub activity. A second image, a languages card, can sit beside it.

<p align="center">
  <img src="https://raw.githubusercontent.com/ITMERowe/git-LD-whale/output/tulkun/tulkun.gif" width="460" alt="The whale swimming under its battle menu" />
</p>
<p align="center">
  <img src="https://raw.githubusercontent.com/ITMERowe/git-LD-whale/output/tulkun/languages.webp" width="360" alt="The languages card" />
</p>

## What it shows

**The Legally Distinct Whale**

Seen from above, it has a pointed snout, a pair of round paddle fins with four fingers each, two small dorsal fins on its shoulders, and a forked tail of four ribbons.

- **Size** grows with your contributions, reaching full size at about 2,800. With the default `annual` window it starts over on January 1st.

- **Colors** come from your top 5 languages, in GitHub's own language colors:
  1. the body
  2. the Tron-style lines: one down the middle of the back, one traced just inside the outline, borders around the pale parts, lines between the paddle fingers, and a disc on each paddle fin (a ring, a center dot and a line down the stalk). Each line has a dark edge so it stands out from the body.
  3. the pale parts: the paddle fingers, the dorsal fins and the rim of the snout
  4. the patches behind the eyes, and the color the two inner tail ribbons fade into
  5. the saddle patch behind the dorsal fins, and the color the two outer tail ribbons fade into

  With fewer than 5 languages, the missing colors fall back to the canon palette: blue `#446abb`, red `#e5534b`, white `#f0f0f0`, yellow `#f2cc60` and teal `#2ab3a6`, in that order. The whale at the top of this page uses the canon palette.

- **How it swims** follows your current streak, over a 9-second loop:

  | Streak | Swim |
  | --- | --- |
  | None, and no contributions this month | Rests deep, tinted blue, barely drifting |
  | None | Hovers a little deeper, drifting slowly |
  | 1 day | Feeds at the surface, with ripples spreading from its head |
  | 2 to 6 days | Cruises one lap of the pond, in strokes and glides |
  | 7 days or more | Darts two fast laps |

**The battle menu**
| On screen | Meaning |
| --- | --- |
| Name | The `name` input, or your login |
| LV | Your level, 1 to 100, from your contributions (see below) |
| HP | Days with at least one contribution, out of the days so far this year |
| EXP | Progress toward the next level |
| Moves | The 4 repos you committed to most; the cursor steps through them |
| COMMITS | Commits on the selected repo's default branch |
| Bottom right | The selected repo's main language |

Each level starts at level³ ÷ 8 contributions, rounded, so levels come quickly at first and slow down later. Some steps along the way:

| Level | Contributions |
| --- | --- |
| 1 | 0 |
| 25 | 1,953 |
| 50 | 15,625 |
| 75 | 52,734 |
| 100 | 125,000 |

**The languages card** shows your top 5 languages by how many of your repos use each, as a bar and a legend.

## Setup

In your profile repository (`YOUR_USERNAME/YOUR_USERNAME`), add `.github/workflows/whale.yml`:

```yaml
name: Update whale

on:
  schedule:
    - cron: "0 0 * * *" # daily
  workflow_dispatch:

permissions:
  contents: write

jobs:
  whale:
    runs-on: ubuntu-latest
    steps:
      - uses: ITMERowe/git-LD-whale@main
        with:
          name: Your Name
```

Run it once from the Actions tab. It pushes `tulkun/tulkun.gif` and `tulkun/languages.webp` to an `output` branch. Then put them in your `README.md`, the whale on the right and the card in the left column:

```html
<a href="#">
  <img align="right" width="460" src="https://raw.githubusercontent.com/YOUR_USERNAME/YOUR_USERNAME/output/tulkun/tulkun.gif" alt="My whale" />
</a>

### Hi, I'm Your Name

<img width="360" src="https://raw.githubusercontent.com/YOUR_USERNAME/YOUR_USERNAME/output/tulkun/languages.webp" alt="My top languages" />

<br clear="right" />
```

The `href="#"` link stops GitHub from opening the GIF when it is clicked.

### Inputs

| Input | Default | What it does |
| --- | --- | --- |
| `name` | your login | Name in the battle menu |
| `canon` | `false` | Set to `true` to use the canon palette instead of your languages |
| `full-hp` | `false` | Set to `true` to draw the HP bar full, at 365/365. The whale at the top of this page uses it |
| `window` | `annual` | `annual` resets on January 1st; `rolling` uses the last 365 days |
| `login` | the repository owner | Account to draw |
| `read-token` | none | A token used only for reading, so private repos can count. The built-in token only sees public ones |
| `output-dir` | `tulkun` | Folder for the images on the output branch |
| `branch` | `output` | Branch the images are pushed to |
| `commit` | `true` | Set to `false` to only render |
| `token` | `github.token` | Token for pushing the images |

To include private repos, create a fine-grained personal access token with read-only access to your repositories, save it as a repository secret named `TULKUN_READ_TOKEN`, and add `read-token: ${{ secrets.TULKUN_READ_TOKEN }}` under `with:`.

## Running it locally

```sh
cargo run --release -- collect YOUR_USERNAME --output snapshot.json
cargo run --release -- render snapshot.json --name "Your Name" --output-dir tulkun
```

`collect` uses `GITHUB_TOKEN` or `GH_TOKEN` when set, then a logged-in `gh` CLI, then GitHub's public API.

## Credits

- Forked from [PramudithaN/git-tulkun](https://github.com/PramudithaN/git-tulkun) (MIT).
- Swimming behaviors adapted from [git-koi](https://github.com/yalongwastaken/git-koi) by Anthony Yalong (MIT).
- Fonts: [Inter](https://rsms.me/inter/) and [Press Start 2P](https://fonts.google.com/specimen/Press+Start+2P), both under the SIL Open Font License (see `assets/`).

MIT License, see [LICENSE](LICENSE).
