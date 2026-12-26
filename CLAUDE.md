# Life Towers

A property-developer game on top of a simulated economy, in Rust with Bevy and egui. `README.md` says how to run it. This file holds what the code does not say: where the game is going, what must stay true, and what to check after a change.

**This repository is public.** Keep keys, tokens and personal details about its owner or anyone else out of files and commit messages.

## Where the game is going

- It is a game of life for businesses. They open, copy good or bad habits from their neighbors, and survive or fail under pressure. The player never runs them. The player buys land, borrows, builds, improves space and chooses tenants.
- Real places, worldwide in the end: real addresses, real plots, and the actual local economy around each, with the player switching between cities. Deep Creek is the first real place. The next one is not chosen.
- Maps are the overview: the real layout of the place, painted like the key art of a modern open-world game: thin dark lines, soft two-tone shade, brush marks and warm late light. Not realistic. Each city gets one palette of its own. Key art and menus have the look at full strength (`--art`), and the map has much less of it (`DRAMA` in `src/gui/real/mod.rs`), so that it stays clear to play on. What the player can act on is the brightest thing on the map, and the rest stays quiet. The office towers still use pixel art. Do not make more of it unless asked.
- Real legal and financial structure: a holding company with a separate company for each development, and honest timing of when owners get money back.
- Realistic odds. Not every business survives and not every project pays. Match published statistics rather than what feels fair.
- Judge a new mechanic by whether it gives the property owner a meaningful choice.

### Deep Creek

- The player builds the village center the city council's plan asks for. Clearing the site is the default. Keeping the old school is an option, and it wins support from residents.
- Recessions must be able to sink the project.
- After opening day the player can add shop buildings and rows of homes, one at a time. The first building loan has to be paid off or swapped for a long-term one first, the new building gets a loan of its own, and owners are paid nothing until that loan is gone.
- The empty lot next to the school is a second place to build (`config/sites/corner-lot.toml`, laid over `deep-creek.toml`).
- Local partners help with the shops, and each wants a promise kept by a date (`src/site/partners.rs`, `src/site/owners.rs`). Their names and terms are in the site's settings. Trust belongs to a city and is shared by the projects there. Help has a small effect, as studies of real programs find, and a project that promises nothing must play exactly as it would without partners.
- The view stays clear. Information sits behind the dock in `src/gui/real/dock.rs`, one panel at a time.
- The menus are in `src/gui/real/menus.rs` and their pictures in `assets/menus/`. Every choice on them must do something. Ask twice only when a game would be lost.

### Saved games

- The game saves itself (`src/gui/real/saves.rs`). A saved game holds everything, the settings of its projects and the figures and lots of its cities included, and the land around its lots lies beside it.
- Old games must keep opening. Give every new field in a saved struct `#[serde(default)]`, with a value that plays as before. `src/site/saved.rs` says what else to do. The games in `tests/saves/` are examples of older versions. Never write one again, but add examples with what is new (`write_examples` in `tests/saves.rs` makes them).
- `saves/` stays out of this repository, because the lists of lots in it may not be shared.

### Growing

- A new game starts small unless the player picks the big start: the empty lot with little cash, and then the school. No place is ever locked. The player needs their part of the owners' money, and what investors ask for falls as their record grows (`src/site/record.rs`, `[record]` and `proven` in the site's settings). Net worth does not count.
- Finished places count in every city. The partners' trust counts only in their own.
- A player has time for two open places with shops. More than that waste rent, or somebody is paid to look after them (`src/site/managers.rs`). Managers pick tenants and keep promises. They never borrow, build, set prices or sell.

### Work for other companies

- Companies in every open city ask the player to put up a building for them, such as a clinic, a store, an office or a depot (`src/site/jobs.rs`, figures in `config/jobs.toml`). They pay for all of it and pay the player a fee in parts, and with the job goes one of three contracts: look after the building for a fee, take a share of the profit for a smaller fee, or buy the land first and let it to them.
- The choice is more money now or a part of it for years. No contract may be the best for everybody: `cargo run --release --example jobs` compares them.
- Extra costs and late days come out of the player's fee, up to all of it. Companies can close, before the building is finished and after. The player never runs one.
- Offers come from the seed, the city and the month. What the player does may only take away an offer or its lot, and never change one.
- A game in which nobody signs must play exactly as it would without such jobs.
- Jobs share the player's time with places, and their money goes through the holding company. They bring some points for the player's record, but fewer than a place of one's own.
- Company names are made up. Towers for other companies come once the player can build towers.

### Cities

- One engine (`src/city/`) runs every city from a file in `data/cities/`. Never write a city's name or figures into the code. Places outside the US must fit too: distances are metric, and the file names its own currency and unit of land.
- A player will hold projects in several cities at once, so cities share no state.
- The player can build on any real empty lot that has room (`src/site/lots.rs`). The lot's outline and streets decide what fits, and `config/lots.toml` holds the prices and rules, by city. A city without prices there shows its lots but cannot be built on.
- Six cities can be built in: Pea Ridge, Leland, Palm Coast, Chesapeake, Durham and Auckland. To add one, make its file in `data/cities/`, its rents, costs, taxes and partners in `config/sites/cities/` (laid over Deep Creek's), and its land prices in `config/lots.toml`. Then name it in `src/city/data.rs` and `src/site/plan.rs`.
- The game also makes a city out of any town by itself (`src/live/`, rules in `config/live.toml`), from live sources. No source covers every town, so each part tries the best one first and passes over what does not work there. What nobody counted is a guess and says so on screen. Never let a source that fails keep the player from getting a city if another can stand in for it.
- Such a city is fetched once, kept in `assets/cities/` and never brought up to date. A saved game has a copy of its own, which comes before any other of that name. It behaves like the six built in, so write nothing that works only for those: ask `CityData::named`, and not a list of names. A new figure in a city's file needs a default, for the cities that were made before it.
- Land records can hold names of owners. The game asks the service to leave out public owners, and must never download a name.
- A city opens when the player first looks at it, and lives through all the months since the game began (`Holding::open`). When it is opened must change nothing. A saved game needs the cities that are open.
- Money is in US dollars everywhere, at a fixed rate abroad. All countries share one economy, tax return and way to finance a project. That is a simplification.
- The land around a lot is real. The first time somebody plans to build there, `src/site/around.rs` downloads it from Overture Maps and keeps the copy in `assets/cities/*/around/`, which stays out of this repository. Until it arrives, or without the web, only the lot's streets are drawn.
- A lot is frozen once it is being built on. Newer data about the real world must never change a project that has begun: not its outline, its neighbors or its city's figures.
- The downloaded land only decides what is drawn. It must not reach the simulation, or the same seed would no longer give the same game.
- `lots.csv` files come from maps that may not be shared. They stay out of this repository.
- Lots are measured from the middle of their city. Making a city's file again can move that middle, and then its list of lots has to be made again too, or every lot is in the wrong place.

## What must stay true

- **Money balances.** It is whole hundredths of a dollar or credit in `i64` (`Money`), with every payment going from one account to another. `imbalance()` must be 0 in both `src/world.rs` and `src/site/venture.rs`.
- **Same seed, same game.** Use `src/rng.rs` for chance in the simulation, never the clock or another random source.
- **A loaded game goes on exactly as it would have.** Leave nothing that matters out of the saved game, and test it when you add something (`tests/saves.rs`).
- **One tick is one day.** The minutes seen on screen are only for show. In a development, a month is 30 days.
- **Two currencies.** The local economy counts in credits and a development counts in dollars. `src/site/village.rs` joins them, at the rate set by `credit` in the site's settings.
- **Projects share only the player.** One holding company (`src/site/holding.rs`) shares its cash, calendar, economy and tax return between projects. A bank that takes one project cannot reach another, and which project is on screen changes nothing.
- **One city for all the projects in it.** `Holding` keeps the cities and moves each once a month, after its projects have had their day.
- **The simulation does not know about the screen.** Nothing outside `src/gui/` and `src/main.rs` may depend on Bevy or egui.
- **Numbers live in `config/`, not in code.** Each figure in `config/sites/` names its source, or says `est.` if it is a guess. Never present an estimate as sourced.
- `bevy`, `bevy_egui`, `egui_plot` and `egui_kittest` must be upgraded together.

The settings and `data/` files are built into the program, so rebuild after editing them.

## After a change

Always run all the tests. Use `--release`, because they simulate years:

```bash
cargo test --release --no-fail-fast
```

If you changed the economy (`src/tick.rs`, `src/evolve.rs`, `src/lease.rs`, `config/default.toml`), also run these in order:

1. `cargo run --release --example trades`: each trade next to US figures.
2. `cargo run --release --example players`: a careful, low-debt developer should usually beat doing nothing, and reckless borrowing should usually lose.
3. `cargo run --release --example train_forecast`: the forecasts in `data/forecast.txt` go stale when the economy changes.

If you changed the city engine (`src/city/`, `config/city.toml`, `data/cities/`), run `cargo run --release --example city -- CITY`: a city should keep growing about as fast as its file says, or slow down to 1.5% a year if that is faster, and a small project should barely move the city around it.

If you changed the city engine or Deep Creek's money, loans or slumps, run `cargo run --release --example deep_creek_stress -- 768`. On 2026-12-24 it gave this for the build-new plan:

| Player | Projects lost |
|---|---|
| Never reacts to trouble | 244 of 768 |
| Borrows the most, but reacts | 29 of 768 |
| Borrows 55% of the cost and puts 3% aside | 0 of 768 |
| The same, and keeps building after opening day | 0 of 768 |

Keep that order. Careful play should almost never lose, and a deep slump 1 to 2 years into building should be the most dangerous time (about 1 in 5 or 6 lost, even when the player reacts). On 2026-12-24 it was 13 of 74.

If you changed how projects share money, also run `cargo run --release --example two_projects -- 96`. Two projects should usually earn more than one, and careful play should still lose neither.

If you changed what investors ask for, or what a project costs the player, run `cargo run --release --example climb -- 48`. From the empty lot, a careful player who keeps promises should usually reach the school in 2 to 4 years, and one who promises nothing should need other places first. On 2026-12-25 they began it after 2.6 years, in 43 of 48 games, and lost nothing. Those who borrowed the most took 3.4 years and lost 2 projects.

If you changed the managers, run `cargo run --release --example managers -- 96`. With four places, looking after two and hiring for the others should earn the most, then hiring for all of them, then doing it all alone. On 2026-12-25 it was $3.04M, $2.83M and $2.31M. Experienced managers earned $2.99M and broke 7 promises, where new ones broke 35.

If you changed the jobs for other companies, run `cargo run --release --example jobs -- 24`. Jobs should be extra money and not a sure thing: looking after a building and sharing its profit should lose money now and then, neither should be the better one in every city, land should seldom lose but tie up a lot of cash for years, and a player who takes one job at a time should earn a little more than one who takes none. On 2026-12-26 a careful player had $1.55M after 15 years without jobs. With one at a time it was $1.85M by looking after buildings, $2.29M by sharing the profit and $1.79M by keeping the land. Taking every job brought $3.48M with paid help and $3.06M without. About 1 in 3 buildings was late, and 1 in 20 companies closed before theirs was finished.

If you changed the partners, run `cargo run --release --example partners -- 192`. Keeping promises should earn a careful player a little more than promising nothing, breaking every promise should earn less than promising nothing, none should lose, and new owners should still fail now and then. On 2026-12-24 it was $2.13M, $1.90M and $1.73M, and 91% of tenants against 85% lasted a year.

If you changed how cities are made (`src/live/`, `config/live.toml`, `data/countries.csv`), make a few, in the United States and elsewhere, with `cargo run --release --example find_city -- "Boise, Idaho"`. It needs the web and takes about a minute each. Then run `examples/lots` on them: a typical lot should pay about as much as in the six cities. On 2026-12-25 nobody lost a project on 362 lots in seven such cities. Shops on a typical lot paid $0.2M to $1.8M, and homes from nothing to $0.14M. In Leland and Auckland it was $0.55M to $0.85M, and -$0.03M to $0.13M.

If you changed how lots are filled or priced, make the lists of lots (see `README.md`) and run `cargo run --release --example lots -- 96 CITY` for each city. The tests also check every real lot where a list is there. Careful play should almost never lose, and a typical lot should pay a little rather than a lot.

If you changed anything on screen, take a picture and look at it:

```bash
cargo run --release -- --until loan --seed 5 --screenshot target/loan.png
```

`--small` begins on the empty lot. `--map FOLDER` looks around in another place from `assets/sites/`. `--city` opens the city map, `--in CITY` does so for another city, also for a town by its name, and `--lot ID` buys an empty lot from the list and looks at it. Together they pick the lot on the map without buying it. `--find TOWN` opens the page for finding a city. `--jobs` opens the page for work for other companies, with an offer if there is one. `--until` also takes `building`, `open`, `settled` (ready to build more) and `trouble`. `--menu SCREEN` opens `title`, `place`, `company`, `plan`, `saved`, `settings`, `sources` or `paused`. `--art` leaves out the panels and turns the light up, for menu art. `--open TAB`, `--color rent` and `--place` open parts of the dock. Pictures need a graphics card or a software renderer, so they may not work on a cloud machine. If you could not look, say so.

## Words on screen

Short and plain, in American spelling, for someone who has never read a loan agreement. Say "the bank takes over in 90 days", not "event of default".

## Map data

`tools/make_site.py` builds `assets/sites/` from public services. Keep the credits in `README.md` and in `config/sources.toml`, which is the text of the page "Sources" in both menus. The maps on screen name nobody, so that they stay clear, and OpenStreetMap lets a game do it in the menu instead. So whoever the `credit` of a map names has to be on that page, and a test looks. The page adds each city with its own `credit` lines. The terms for the plot outline are not confirmed, so ask the City of Chesapeake before selling anything that contains it. When calling outside services, send a generic User-Agent and nothing about the owner.
