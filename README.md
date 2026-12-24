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

Other ways to start:

```bash
cargo run --release -- --until open                 # Deep Creek, a year after opening
cargo run --release -- --until trouble --seed 52    # the loan comes due in a slump
cargo run --release -- --start 1                    # office towers, starting in a small town
cargo run --release -- --place auckland-new-lynn    # look around New Lynn, Auckland (map only, nothing to build yet)
cargo test --release                                # all tests
```

## Where things are

- `src/`: the simulation. `src/site/` is the real-place project, and `src/gui/` is everything on screen.
- `config/`: every number the game uses. `config/sites/deep-creek.toml` names the source of each figure or marks it as an estimate.
- `data/`: US employment, business survival and trade figures.
- `examples/`: experiments that play many games and print the results.
- `tools/make_site.py`: builds the map of a real place from public data. `tools/make_site_nz.py` does the same for a place in Auckland, New Zealand, and also lists every lot with its zone.

## Map data and credits

- Streets, buildings, water and shops: © [OpenStreetMap contributors](https://www.openstreetmap.org/copyright). `assets/sites/deep-creek/map.json` contains data from OpenStreetMap, available under the [Open Database License](https://opendatacommons.org/licenses/odbl/).
- Aerial photo: USGS and USDA, The National Map.
- Heights of ground, buildings and trees: USGS 3D Elevation Program.
- Outline of the plot: City of Chesapeake open data.
- New Lynn, Auckland (`assets/sites/auckland-new-lynn/`), changed to fit the game:
  - Lots and building outlines: © Toitū Te Whenua Land Information New Zealand, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
  - Zones: Auckland Council, Auckland Unitary Plan, CC BY 4.0. The council calls them indicative only.
  - Heights: Auckland LiDAR 2024 by Woolpert for Auckland Council and Regional Software Holdings, by way of Land Information New Zealand, CC BY 4.0.
  - Aerial photo: Auckland 0.075 m photos 2024-2025 by Aerial Surveys for Auckland Council, by way of Land Information New Zealand, CC BY 4.0.
  - Streets, water and places: © OpenStreetMap contributors, Open Database License.
- Pixel art for the office towers: made with PixelLab.

This is a game about a real place, not an appraisal, investment advice or a proposal to the city. It is not connected to the City of Chesapeake or Auckland Council.
