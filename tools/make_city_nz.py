# /// script
# requires-python = ">=3.11"
# ///
"""Build the city file that the city engine runs on, for a city in New Zealand.

    python3 tools/make_city_nz.py auckland-nz          # writes data/cities/auckland-nz.json
    python3 tools/make_city_nz.py auckland-nz --lots   # also writes the empty lots, for your own use

It writes the same fields as make_city.py, from New Zealand's own counts:

* neighborhoods: statistical areas 2 of 2023 (Stats NZ, CC BY 4.0)
* people, homes, incomes and workers: 2023 census (Stats NZ, CC BY 4.0)
* jobs by trade: business demography, February 2026, and 2016 for growth (Stats NZ, CC BY 4.0)
* cars a day on the streets: Auckland Transport, CC BY 4.0. It does not say how many lanes there
  are, so a street with more than 20,000 cars a day counts as four lanes and any other as two (est.).
  Motorways belong to somebody else and are left out, as they are in American cities.

Nobody lists the empty lots here. A lot counts as empty when no building outline has its middle on it.
Some of them are car parks or yards, or are being built on. The lots, buildings and roads are from
Land Information New Zealand (CC BY 4.0) and the zones from the Auckland Unitary Plan. The council
says its zones are indicative, and asks not to republish a large part of them, so the list stays on
your own computer.
"""
import collections, csv, io, json, math, sys, tomllib, zipfile

from make_city import ROOT, by_number, fetch, within, write_lots

STATS = "https://services2.arcgis.com/vKb0s8tBIA3bdocZ/arcgis/rest/services"
JOBS = "https://www.stats.govt.nz/assets/Uploads/New-Zealand-business-demography-statistics/New-Zealand-business-demography-statistics-At-February-2026/Download-data/geographic-units-by-industry-and-statistical-area-2000-2026-descending-order.zip"
CARS = "https://services2.arcgis.com/JkPEgZJGxhSjYOo0/arcgis/rest/services/TrafficService/FeatureServer/0"
LINZ = "https://services.arcgis.com/xdsHIIxuCWByZiCB/arcgis/rest/services"
ZONES = "https://services1.arcgis.com/n4yPwebTjJCmXB6W/arcgis/rest/services/Unitary_Plan_Base_Zone/FeatureServer/0"
YEAR, BEFORE = "2026", "2016"
# The game's eight trades as industries (ANZSIC 2006): shops, tech, finance, cafes, freight, clinics,
# consulting, property. Computer system design is counted with tech.
TRADES = [["G"], ["J", "M70"], ["K"], ["H"], ["I"], ["Q"], ["M"], ["L"]]
SERVICES = ["P", "Q", "O"]  # schools, health, public offices
# Zones where homes or shops may be built. Industry is left out: shops are not welcome there.
BUILD = {"homes": [8, 18, 19, 60, 70, 71, 72], "shops": [7, 10, 12, 22, 44, 49]}
SMALLEST, LARGEST = 1000, 80000  # square metres


def main():
    slug = sys.argv[1]
    city = tomllib.loads((ROOT / f"tools/cities/{slug}.toml").read_text())
    west, south, east, north = city["box"]
    mid = [(south + north) / 2, (west + east) / 2]
    kx, ky = 111.32 * math.cos(math.radians(mid[0])), 110.95
    local = lambda lon, lat: ((lon - mid[1]) * kx, (lat - mid[0]) * ky)
    box = dict(geometry=",".join(map(str, city["box"])), geometryType="esriGeometryEnvelope", inSR=4326, spatialRel="esriSpatialRelIntersects")
    code = "SA22023_V1_00"

    def census(name, layer, fields):
        rows = by_number(f"{STATS}/2023_Census_{name}_by_SA2/FeatureServer/{layer}", where="1=1", outFields=",".join([code, *fields]), returnGeometry="false", step=1000, **box)
        # Counts that are kept secret or do not exist are below zero.
        return {f["attributes"][code]: [max(f["attributes"][k] or 0, 0) for k in fields] for f in rows}

    print("neighborhoods", flush=True)
    found = by_number(f"{STATS}/2023_Census_change_in_occupied_and_unoccupied_private_dwellings_by_SA2/FeatureServer/0", where="1=1",
                      outFields=f"{code},LAND_AREA_SQ_KM,VAR_1_6,VAR_1_7,VAR_1_9", maxAllowableOffset=0.0012, geometryPrecision=5, **box)
    print("people and income", flush=True)
    people, work = census("totals_by_topic_for_individuals", 0, ["VAR_1_3"]), census("totals_by_topic_for_individuals", 2, ["VAR_2_429", "VAR_2_430"])
    income = census("totals_by_topic_for_households", 0, ["VAR_4_225"])
    print("jobs", flush=True)
    jobs, before = collections.defaultdict(dict), {}
    pack = zipfile.ZipFile(io.BytesIO(fetch(JOBS)))
    with pack.open(next(n for n in pack.namelist() if n.endswith(".csv"))) as f:
        for row in csv.DictReader(io.TextIOWrapper(f)):
            if row["Area"][0] == "A" and row["Area"][1:].isdigit():
                if row["year"] == YEAR:
                    jobs[row["Area"][1:]][row["anzsic06"]] = int(row["ec_count"])
                elif row["year"] == BEFORE and row["anzsic06"] == "Total":
                    before[row["Area"][1:]] = int(row["ec_count"])
    print("cars", flush=True)
    roads = [(*local(f["geometry"]["x"], f["geometry"]["y"]), int(f["attributes"]["adt"])) for f in by_number(CARS, where="adt>0", outFields="adt", geometryPrecision=5, step=2000, **box)]

    typical = sorted(v[0] for v in income.values() if v[0])[len(income) // 2]
    zones = []
    for f in sorted(found, key=lambda f: f["attributes"][code]):
        a = f["attributes"]
        z, rings = a[code], (f.get("geometry") or {}).get("rings")
        if not rings or not max(a["VAR_1_9"], 0) + jobs[z].get("Total", 0):
            continue
        ring = [local(*p) for p in max(rings, key=len)]
        turn = [(p[0] * q[1] - q[0] * p[1]) for p, q in zip(ring, ring[1:])]
        x, y = (sum((p[k] + q[k]) * t for p, q, t in zip(ring, ring[1:], turn)) / (3 * sum(turn)) for k in (0, 1))
        if abs(x) > (east - west) / 2 * kx or abs(y) > (north - south) / 2 * ky:
            continue
        near = sorted(roads, key=lambda r: (r[0] - x) ** 2 + (r[1] - y) ** 2)[:40]
        cars = max(r[2] for r in near)
        w = jobs[z]
        trades = [sum(w.get(k, 0) for k in t) for t in TRADES]
        trades[6] -= w.get("M70", 0)
        zones.append(dict(
            id=z, at=[round(x, 3), round(y, 3)], inside=True, km2=round(a["LAND_AREA_SQ_KM"], 3),
            people=people.get(z, [0])[0], homes=max(a["VAR_1_9"], 0), lived_in=max(a["VAR_1_7"], 0), income=int(income.get(z, [0])[0] or typical),
            workers=sum(work.get(z, [0])), jobs=[max(t, 0) for t in trades], all_jobs=w.get("Total", 0), services=sum(w.get(k, 0) for k in SERVICES),
            cars=cars, lanes=4 if cars > 20000 else 2, outline=[[round(v, 3) for v in p] for p in ring],
        ))
    ours = {z["id"] for z in zones}
    grew = lambda now, then, years: round((now / then) ** (1 / years) - 1, 5)
    homes = [sum(max(f["attributes"][k], 0) for f in found if f["attributes"][code] in ours) for k in ("VAR_1_9", "VAR_1_6")]
    out = dict(
        name=city["name"], code="02", currency="NZ$", land="hectares", drive_left=True, credit="Stats NZ, Auckland Transport", middle=[round(m, 5) for m in mid],
        jobs_growth=grew(sum(z["all_jobs"] for z in zones), sum(before.get(k, 0) for k in ours), int(YEAR) - int(BEFORE)), homes_growth=grew(*homes, 5), zones=zones,
    )
    path = ROOT / f"data/cities/{slug}.json"
    path.write_text(json.dumps(out, separators=(",", ":")).replace('{"id"', '\n{"id"') + "\n")
    print(f"{path.name}: {len(zones)} neighborhoods, {sum(z['people'] for z in zones):,} people, {sum(z['homes'] for z in zones):,} homes, {sum(z['all_jobs'] for z in zones):,} jobs, jobs {out['jobs_growth']:+.2%} and homes {out['homes_growth']:+.2%} a year, {path.stat().st_size:,} bytes")
    if "--lots" in sys.argv:
        list_lots(slug, local, box)


class Grid:
    """Finds what is near a point, in squares of a quarter of a kilometre."""
    def __init__(self):
        self.cells = collections.defaultdict(list)

    def add(self, points, thing):
        lo, hi = ([f(p[k] for p in points) for k in (0, 1)] for f in (min, max))
        for gx in range(math.floor(lo[0] * 4), math.floor(hi[0] * 4) + 1):
            for gy in range(math.floor(lo[1] * 4), math.floor(hi[1] * 4) + 1):
                self.cells[gx, gy].append(thing)

    def at(self, p):
        return self.cells.get((math.floor(p[0] * 4), math.floor(p[1] * 4)), ())


def list_lots(slug, local, box):
    rings = lambda f: [[local(*p) for p in ring] for ring in (f.get("geometry") or {}).get("rings") or []]
    print("zones", flush=True)
    zones = Grid()
    for use, codes in BUILD.items():
        for f in by_number(ZONES, where=f"ZONE IN ({','.join(map(str, codes))})", outFields="ZONE", maxAllowableOffset=0.00002, geometryPrecision=6, **box):
            if r := rings(f):
                zones.add([p for ring in r for p in ring], (use, r))
    print("lots", flush=True)
    lots = []
    for f in by_number(f"{LINZ}/LINZ_NZ_Primary_Parcels/FeatureServer/0", where=f"calc_area BETWEEN {SMALLEST} AND {LARGEST} AND parcel_intent IN ('Fee Simple Title','DCDB')",
                       outFields="id,appellation,calc_area", maxAllowableOffset=0.000005, geometryPrecision=7, step=1000, **box):
        r = rings(f)
        if not r:
            continue
        # A point that is surely on the lot, even if the lot is bent.
        p = spot(r)
        use = p and next((u for u, z in zones.at(p) if within(p, z)), None)
        if use:
            lots.append((f["attributes"], use, r))
    print(f"buildings, for {len(lots)} lots", flush=True)
    built = Grid()
    for k, lot in enumerate(lots):
        built.add([p for ring in lot[2] for p in ring], k)
    full = set()
    for f in by_number(f"{LINZ}/LINZ_NZ_Building_Outlines/FeatureServer/0", where="1=1", outFields="OBJECTID", returnGeometry="false", returnCentroid="true", geometryPrecision=6, step=2000, **box):
        c = f.get("centroid")
        if c:
            p = local(c["x"], c["y"])
            full.update(k for k in built.at(p) if k not in full and within(p, lots[k][2]))
    print("streets", flush=True)
    lines = []
    for f in by_number(f"{LINZ}/LINZ_NZ_Addresses_Roads/FeatureServer/0", where="1=1", outFields="full_road_name_ascii", geometryPrecision=6, step=1000, **box):
        name = (f["attributes"]["full_road_name_ascii"] or "").replace(",", " ")
        lines += [(name, "S1100" if "Motorway" in name else "S1400", [local(*p) for p in path]) for path in (f.get("geometry") or {}).get("paths", [])]
    empty = [(str(a["id"]), use, a["calc_area"] / 1e4, max(r, key=len)[:-1]) for k, (a, use, r) in enumerate(lots) if k not in full]
    write_lots(slug, empty, lines)


def spot(rings):
    """The middle of the widest stretch across the middle of an outline."""
    ys = [p[1] for p in rings[0]]
    y = (min(ys) + max(ys)) / 2 + 1e-7
    xs = sorted(a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) for ring in rings for a, b in zip(ring, ring[1:]) if (a[1] > y) != (b[1] > y))
    return max((((b - a), ((a + b) / 2, y)) for a, b in zip(xs[::2], xs[1::2])), default=(0, None))[1]


if __name__ == "__main__":
    main()
