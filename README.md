# Life Towers

A property-developer game on top of a living economy. Businesses open, copy what works for their neighbors, grow, struggle and close. The player buys land, borrows, builds and finds tenants, and gets paid years later if the economy allows it.

The first real place in the game is the closed Deep Creek school in Chesapeake, Virginia. Clear the site or restore the school, win the council's vote, and try to keep the bank away through the next recession.

![The village after opening](docs/deep-creek-village.png)

## Run it

You need [Rust](https://rustup.rs) 1.97.1 or newer.

```bash
git clone https://github.com/srmcguirt/life-towers.git
cd life-towers
cargo run --release
```

The first build takes several minutes. Run the game from the project folder, because it loads its pictures and maps from `assets/`.

- **Windows:** the Rust installer asks for the Visual Studio C++ Build Tools. Accept that.
- **Linux:** Bevy needs a few system packages. See [Bevy's list](https://github.com/bevyengine/bevy/blob/main/docs/linux_dependencies.md).

So far it has only been built and played on a Mac.

That opens the title screen. Anything after the `--` goes straight to the game:

```bash
cargo run --release -- --seed 5                     # Deep Creek from the first day, with the same luck every time
cargo run --release -- --small                      # start small, on the empty lot next to the school
cargo run --release -- --until open                 # Deep Creek, a year after opening
cargo run --release -- --until settled              # Deep Creek, ready for a third building
cargo run --release -- --until open --second        # the same, with shops on the lot next door
cargo run --release -- --until trouble --seed 52    # the loan comes due in a slump
cargo run --release -- --start 1                    # office towers, starting in a small town
cargo run --release -- --city --in durham-nc        # the city map of another city
cargo run --release -- --city --in "Boise, Idaho"   # the same for any town, which is made first if need be
cargo run --release -- --jobs                       # work for other companies
cargo run --release -- --map auckland-new-lynn      # look around New Lynn, Auckland (map only)
cargo test --release                                # all tests
```

## Playing Deep Creek

**New game** starts with the place, and then your company and how you want to start:

| Start | You have | First project |
|---|---|---|
| Small | $1 million | Shops on the empty lot next to the school. Work up to the school from there |
| Big | $4 million | The old school. One more step asks what happens to it, with figures from the game you are about to play |

The first step also leads to the office towers in made-up cities and to a look around New Lynn.

The menu button at the top right, or Esc when nothing is open, pauses the game. Settings are kept in `config/settings.toml`. Delete the file to go back to the usual ones.

The game saves itself while you play and when you stop, so you can quit at any time. **Continue** on the title screen goes on with the last game, and **Saved games** lists all of them. Each has a folder of its own in `saves/`, which you can copy to another computer. If a game cannot be saved, for example because the disk is full, the pause menu says so and the game asks before anything is lost. The office towers are not saved.

The dock along the bottom has three groups. One panel is open at a time, and Esc shuts it.

| Group | Buttons | Keys |
|---|---|---|
| Build | Shops, Homes, Outdoors, Improve | 1 to 4 |
| Manage | Tenants, Money, Neighbors | 5 to 7 |
| Look | Map, City, Results | 8, 9, 0 |

Drag the map to move, right-drag or press Q and E to turn it, and scroll to zoom. Space runs and pauses the game. The round pieces on the map open the panel they stand for.

Press the project's name at the top left for your other projects and land for sale. All projects share your cash, the calendar and the economy, but each has its own company and loan. The school and the empty lot next to it are both there, whichever you begin with.

### Your record

The bank lends part of what a project costs, and its owners pay the rest. Investors ask somebody new to bring 20% of the owners' money. A good record brings that down, so the same cash builds more.

| What counts | Points |
|---|---|
| A place that opened | 1 |
| Its building loan, paid off | 1 |
| A local partner in the same city who trusts you | 1 |
| Two finished buildings for other companies, up to 2 points | 1 |
| A place that the bank took | -2 |

With 3 points they ask for 10%, and with 5 for 5%. You can always bring more, and then you own more. Your points are in the list of projects.

### Managers

You have time to look after two open places with shops. With more, each of them wastes part of its rent, and the neighbors see the mess. Under **Tenants** you can pay somebody a share of the rent to look after a place. A new manager is cheap but can miss a promise, and an experienced one costs more and seldom does. They pick the tenants and do what you promised local partners. Loans, building and selling stay with you.

### Work for other companies

A clinic, a store, an office or a depot can ask you to put up its building. The company pays for all of it, and pays you a fee in parts. Extra costs and late days come out of your fee. Press the project's name at the top left to see who is asking, or look for **Wanted** on the city map. With every job you choose one of three contracts:

| Contract | Now | Later | The catch |
|---|---|---|---|
| Look after it | The full fee | A small fee each month | It takes some of your time, and they can stop after three years |
| Share the profit | A smaller fee | Part of the profit, and of the price when the owners sell | A slump can leave little to share |
| Keep the land | The full fee, but you buy the land first | Rent for the land, and one day the building is yours | It ties up a lot of cash |

The page shows how each contract would turn out in 100 possible futures. Companies trust you with larger buildings once you have finished some, and each job takes as much of your time as a place of your own, unless you pay somebody to run it. A company can also close down before you are done.

### Local partners

Five partners in the city can help with the shops. Each wants a promise kept by a date, counted from opening day. Find them under **Neighbors**.

| Partner | Brings | Wants |
|---|---|---|
| City business office | A grant | Jobs within 3 years. Miss them and you pay part of it back |
| Small business center | New owners for your empty shops, for you to choose from | A few starter leases: low rent, and you pay for fitting out |
| Community lender | Loans for owners short of savings | A long lease |
| Main Street group | Shoppers on market days | Two years of markets, and local shops first |
| College | Trained staff | An empty shop for a year |

Keep a promise and they trust you more, bring more people and speak up for you with the council. Break one and every partner in that city hears about it. So do tenants: they pay less rent and come more slowly until your name mends.

Most partners have the names of real organizations in or near each city, but what they offer in the game is made up. None of them has anything to do with it.

## Where things are

- `src/`: the simulation. `src/site/` is the real-place project, and `src/gui/` is everything on screen.
- `src/gui/real/`: Deep Creek, painted from the real layout. `ink.wesl` does the light and color, and `lines.wesl` the brush marks and thin dark lines.
- `config/`: every number the game uses. `config/sites/` names the source of each figure or marks it as an estimate.
- `src/city/`: the city around the projects: people, homes, jobs, roads, services, zoning and empty lots.
- `data/`: US employment, business survival and trade figures. `data/cities/` holds one file for each city.
- `examples/`: experiments that play many games and print the results.
- `tools/make_site.py`: builds the map of a real place from public data. `tools/make_site_nz.py` does the same for a place in Auckland, New Zealand, and also lists every lot with its zone.
- `src/live/`: makes a city out of live data, by the rules in `config/live.toml`.
- `tools/make_countries.py`: builds `data/countries.csv`, what the game knows about each country.
- `tools/make_city.py`: builds a city file for any US town or county from public data. `tools/make_city_nz.py` does the same for New Zealand.

## Any other city

Six cities come with the game, and any other town in the world can join them. Press **City**, then **City map**, then **Find a city**, and type its name. About a minute later it is on the map, and you can build there as in the others. You can play on while the game looks.

For each part of a city the game goes to the best public source that works there, and passes over those that do not:

| Part | United States | Everywhere else |
|---|---|---|
| People and incomes | Counted (Census Bureau) | People on each square kilometer, worked out from censuses and satellite pictures (WorldPop). Incomes are a guess from the whole country's (World Bank) |
| Jobs | Counted (Census Bureau) | A guess from every business on the map (Overture Maps) |
| Traffic | Counted (Federal Highway Administration) | A guess from the size of each road |
| Empty lots | The land records of the county or state, where they are on the web | The same: national records in New Zealand, France, the Netherlands, Czechia, Estonia and most of Australia, and others where the game finds them |
| Rents, prices and costs | A guess from what homes are worth and builders earn there | A guess from what things cost in the country |

Where nobody shows the lots, open ground beside the streets stands in for them. **What this city is made from**, next to the map, says where each part comes from and whether it was counted, read from a map or guessed.

A city is made once and kept in `assets/cities/`. It stays as it was on that day, however the real town changes, and a saved game has a copy of its own. To make one again, delete its folder there. The sources learn which town is wanted, and nothing about you. What the game finds may not always be shared, so keep it to yourself.

## Empty lots

You can build on the real empty lots of the six cities that come with the game. Press **City**, then **City map**, choose a city at the top, and click a dot to see what fits there and what it might cost. The lots, their outlines and their streets are real, but the prices are guesses, and nobody has said that a lot is for sale.

| City | Size | Make its list of lots with |
|---|---|---|
| Pea Ridge, Arkansas | small town | `python3 tools/make_city.py pea-ridge-ar --lots` |
| Leland, North Carolina | town | `python3 tools/make_city.py leland-nc --lots` |
| Palm Coast, Florida | city | `python3 tools/make_city.py palm-coast-fl --lots` |
| Chesapeake, Virginia | city | `python3 tools/make_city.py chesapeake-va --lots` |
| Durham, North Carolina | big city | `python3 tools/make_city.py durham-nc --lots` |
| Auckland, New Zealand | big city | `python3 tools/make_city_nz.py auckland-nz --lots` |

The game can make a list by itself: press **Look for empty lots** where one is missing. The commands above do it more carefully, with what the tax office calls each lot. The lists are not part of this repository, because not every map they come from may be shared. Chesapeake's is under [CC BY-NC-ND 4.0](https://catalog.data.gov/dataset/parcels-627cf), for one. Without a list you can still look at the city, but not build there. Python 3.11 or newer is all you need. Each list takes a few minutes, and the map services are sometimes too busy: then run the command again, and it goes on where it stopped.

Rents, prices, building costs and taxes differ by city (`config/sites/cities/`). In Auckland all prices are in US dollars, at a fixed exchange rate.

When you start planning on a lot, the game downloads the real land around it: buildings, roads, water, woods and shops in a square of 3 km. That needs the web and takes a few seconds, and happens once for each lot. The copy stays in the city's own folder, such as `assets/cities/chesapeake-va/around/`, and is not updated, so a place does not change while you build there. Delete a lot's file there to fetch it again. A saved game has a copy of its own, and keeps the list of lots it began with. The ground is drawn level, and trees stand where satellites saw woods, not each in its real place. Buildings without a known height get a usual one for their size.

## Map data and credits

The game names all of these on the page **Sources**, in the title menu and in the pause menu. The maps themselves carry no such line, so add "© OpenStreetMap contributors" to a picture of a map that you share.

- Streets, buildings, water and shops: © [OpenStreetMap contributors](https://www.openstreetmap.org/copyright). `assets/sites/deep-creek/map.json` contains data from OpenStreetMap, available under the [Open Database License](https://opendatacommons.org/licenses/odbl/).
- Aerial photo, used to place the trees: USGS and USDA, The National Map.
- Heights of ground, buildings and trees: USGS 3D Elevation Program.
- Outline of the United States on the menus: U.S. Census Bureau, by way of [us-atlas](https://github.com/topojson/us-atlas) (ISC license).
- People, homes, incomes and jobs: U.S. Census Bureau (American Community Survey and LEHD).
- Cars a day on main roads: Federal Highway Administration (HPMS).
- Land around the empty lots: © OpenStreetMap contributors, [Overture Maps Foundation](https://overturemaps.org). Woods, crops and wetland: © ESA WorldCover project 2020 / Contains modified Copernicus Sentinel data (2020) processed by ESA WorldCover consortium (CC BY 4.0). The game downloads this itself, and none of it is in this repository.
- Streets beside the empty lots: U.S. Census Bureau (TIGERweb), and Land Information New Zealand in Auckland.
- Empty lots, none of which are in this repository: City of Chesapeake; Arkansas GIS Office and Benton County; NC OneMap with Brunswick County and Durham County; Florida Department of Revenue and Flagler County; Land Information New Zealand (CC BY 4.0), with zones from the Auckland Unitary Plan.
- Auckland's people, homes, incomes, jobs and neighborhoods (`data/cities/auckland-nz.json`), changed to fit the game: Stats NZ, CC BY 4.0. Cars a day: Auckland Transport, CC BY 4.0.
- Cities that the game finds by itself. It downloads all of this, and only the figures by country (`data/countries.csv`) are in this repository:
  - Names of towns: [GeoNames](https://www.geonames.org), CC BY 4.0.
  - People on each square kilometer: [WorldPop](https://www.worldpop.org), University of Southampton, CC BY 4.0.
  - Buildings, businesses, roads and borders: © OpenStreetMap contributors, Overture Maps Foundation.
  - Incomes, prices, exchange rates and work by country: World Bank, CC BY 4.0. People in a household: United Nations, CC BY 3.0 IGO. Company tax rates: [Tax Foundation](https://taxfoundation.org/copyright-notice/), CC BY-NC 4.0 (not for commercial use).
  - What builders earn in the United States: Bureau of Labor Statistics.
  - Lots: the records named on that page, city by city, each with terms of its own.
- Outline of the plot: City of Chesapeake open data.
- Fonts: Barlow and Barlow Condensed by Jeremy Tribby, under the SIL Open Font License (`assets/fonts/OFL.txt`).
- New Lynn, Auckland (`assets/sites/auckland-new-lynn/`), changed to fit the game:
  - Lots and building outlines: © Toitū Te Whenua Land Information New Zealand, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
  - Zones: Auckland Council, Auckland Unitary Plan, CC BY 4.0. The council calls them indicative only.
  - Heights: Auckland LiDAR 2024 by Woolpert for Auckland Council and Regional Software Holdings, by way of Land Information New Zealand, CC BY 4.0.
  - Aerial photo: Auckland 0.075 m photos 2024-2025 by Aerial Surveys for Auckland Council, by way of Land Information New Zealand, CC BY 4.0.
  - Streets, water and places: © OpenStreetMap contributors, Open Database License.
- Pixel art for the office towers: made with PixelLab.

This is a game about a real place, not an appraisal, investment advice or a proposal to the city. It is not connected to any of the cities in it or to Auckland Council.
