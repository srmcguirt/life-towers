# /// script
# requires-python = ">=3.11"
# ///
"""Build the city file that the city engine runs on, for any county in the United States.

The file itself is not American: distances are metric, and it names its own currency, the unit
land is sold in, and whom to credit. A city elsewhere needs another tool that writes the same
fields from that country's census.

    python3 tools/make_city.py chesapeake-va          # writes data/cities/chesapeake-va.json
    python3 tools/make_city.py chesapeake-va --lots   # also writes the empty lots, for your own use

A new city needs only a file in tools/cities/. Everything but the lots is made by the US
government and free of copyright, and what is downloaded is kept in target/city-cache:

* neighborhoods: census block groups (Census Bureau, TIGERweb)
* people, homes, income: American Community Survey, 2020-24
* jobs by trade, and where workers live: LEHD LODES 8, 2024, and 2014 for growth
* cars a day and lanes of the main roads: FHWA Highway Performance Monitoring System
* streets beside the empty lots: Census Bureau, TIGERweb

Neighborhoods up to 8 km outside the county are included, because people cross the line to work
and shop, as long as they are in the same state.
Coordinates in the output are kilometres east (x) and north (y) of the middle of the county.
"""
import collections, csv, gzip, hashlib, io, json, math, pathlib, sys, time, tomllib, urllib.parse, urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
CACHE = ROOT / "target/city-cache"
TIGER = "https://tigerweb.geo.census.gov/arcgis/rest/services/TIGERweb/tigerWMS_Current/MapServer"
ACS = "https://www2.census.gov/programs-surveys/acs/summary_file/{y}/table-based-SF/data/5YRData/acsdt5y{y}-{t}.dat"
LODES = "https://lehd.ces.census.gov/data/lodes/LODES8/{s}/{k}/{s}_{k}_S000_JT00_{y}.csv.gz"
HPMS = "https://geo.dot.gov/server/rest/services/Hosted/HPMS_FULL_{s}_{y}/FeatureServer/0"
YEAR, BEFORE, ROADS = 2024, 2014, 2020
AROUND = 8.0  # km
STREETS = "https://tigerweb.geo.census.gov/arcgis/rest/services/TIGERweb/Transportation/MapServer"
CLOSE = 60.0  # metres from a lot within which its streets are listed
# The game's eight trades, as industry sectors: shops, tech, finance, cafes, freight, clinics,
# consulting, property. Law and accounting are counted with consulting here.
TRADES = ["CNS07", "CNS09", "CNS10", "CNS18", "CNS08", "CNS16", "CNS12", "CNS11"]
SERVICES = ["CNS15", "CNS16", "CNS20"]  # schools, health, public offices


def fetch(url, data=None):
    CACHE.mkdir(parents=True, exist_ok=True)
    body = urllib.parse.urlencode(data).encode() if data else None
    f = CACHE / hashlib.sha256(url.encode() + (body or b"")).hexdigest()[:24]
    if not f.exists():
        req = urllib.request.Request(url, body, {"User-Agent": "life-towers-game/0.1"})
        for wait in (2, 5, 15, None):
            try:
                f.write_bytes(urllib.request.urlopen(req, timeout=300).read())
                break
            except OSError as e:
                if wait is None:
                    raise
                print("trying again:", e, flush=True)
                time.sleep(wait)
    return f.read_bytes()


def layer(url, **q):
    """Every feature of a map layer that matches."""
    out, step = [], int(q.pop("step", 1000))
    while True:
        got = json.loads(fetch(url + "/query", dict(q, f="json", outSR=4326, resultOffset=len(out), resultRecordCount=step)))
        if "error" in got:
            sys.exit(f"{url}: {got['error']}")
        out += got["features"]
        if not got["features"] or not (got.get("exceededTransferLimit") or len(got["features"]) == step):
            return out


def acs(table, year=YEAR):
    """First columns of a survey table, by place code."""
    rows = {}
    for line in io.StringIO(fetch(ACS.format(y=year, t=table)).decode()):
        if line.startswith(("1500000US", "0500000US")):
            cell = line.rstrip("\n").split("|")
            rows[cell[0].split("US")[1]] = [float(c) if c else 0.0 for c in cell[1::2]]
    return rows


def lodes(state, kind, year):
    """Jobs (wac) or working residents (rac) by block group."""
    out = collections.defaultdict(collections.Counter)
    text = gzip.decompress(fetch(LODES.format(s=state.lower(), k=kind, y=year))).decode()
    for row in csv.DictReader(io.StringIO(text)):
        at = out[row["w_geocode" if kind == "wac" else "h_geocode"][:12]]
        for k in {"C000", *TRADES, *SERVICES}:
            at[k] += int(row[k])
    return out


def main():
    slug = sys.argv[1]
    city = tomllib.loads((ROOT / f"tools/cities/{slug}.toml").read_text())
    county, state = city["county"], city["state"]
    base = layer(TIGER + "/10", where=f"STATE='{county[:2]}' AND COUNTY='{county[2:]}'", outFields="GEOID,CENTLAT,CENTLON", returnGeometry="false")
    mid = [sum(float(f["attributes"][k]) for f in base) / len(base) for k in ("CENTLAT", "CENTLON")]
    kx, ky = 111.32 * math.cos(math.radians(mid[0])), 110.95

    def local(lon, lat):
        return (lon - mid[1]) * kx, (lat - mid[0]) * ky

    spots = [local(float(f["attributes"]["CENTLON"]), float(f["attributes"]["CENTLAT"])) for f in base]
    lo = [min(p[k] for p in spots) - AROUND for k in (0, 1)]
    hi = [max(p[k] for p in spots) + AROUND for k in (0, 1)]
    area = ",".join(f"{v:.5f}" for v in (lo[0] / kx + mid[1], lo[1] / ky + mid[0], hi[0] / kx + mid[1], hi[1] / ky + mid[0]))
    box = dict(geometry=area, geometryType="esriGeometryEnvelope", inSR=4326, spatialRel="esriSpatialRelIntersects")
    print("neighborhoods", flush=True)
    found = layer(TIGER + "/10", where=f"STATE='{county[:2]}'", outFields="GEOID,CENTLAT,CENTLON,AREALAND", maxAllowableOffset=0.0012, geometryPrecision=5, step=200, **box)
    print("people, homes and income", flush=True)
    homes, people, income, then = acs("b25002"), acs("b01003"), acs("b19013"), acs("b25002", 2021)
    print("jobs", flush=True)
    work, live = lodes(state, "wac", YEAR), lodes(state, "rac", YEAR)
    earlier = lodes(state, "wac", BEFORE)
    print("roads", flush=True)
    roads = []
    for f in layer(HPMS.format(s=state, y=ROADS), where="aadt>0 AND f_system BETWEEN 2 AND 5", outFields="aadt,through_lanes", maxAllowableOffset=0.001, geometryPrecision=5, step=2000, **box):
        a = f["attributes"]
        for path in (f.get("geometry") or {}).get("paths", []):
            p = path[len(path) // 2]
            roads.append((*local(p[0], p[1]), a["aadt"], a["through_lanes"] or 2))

    zones = []
    typical = income[county][0]
    for f in sorted(found, key=lambda f: f["attributes"]["GEOID"]):
        a = f["attributes"]
        code = a["GEOID"]
        x, y = local(float(a["CENTLON"]), float(a["CENTLAT"]))
        inside = code.startswith(county)
        if not inside and min((x - p[0]) ** 2 + (y - p[1]) ** 2 for p in spots) > AROUND**2:
            continue
        h, w, near = homes.get(code, [0, 0, 0]), work[code], sorted(roads, key=lambda r: (r[0] - x) ** 2 + (r[1] - y) ** 2)[:12]
        # The busiest of the nearest stretches of road is the one people wait on.
        road = max(near, key=lambda r: r[2])
        earn = income.get(code, [0])[0]
        ring = max(f["geometry"]["rings"], key=len) if inside else []
        zones.append(dict(
            id=code, at=[round(x, 3), round(y, 3)], inside=inside, km2=round(float(a["AREALAND"]) / 1e6, 3),
            people=int(people.get(code, [0])[0]), homes=int(h[0]), lived_in=int(h[1]), income=int(earn if earn > 0 else typical),
            workers=live[code]["C000"], jobs=[w[t] for t in TRADES], all_jobs=w["C000"],
            services=w["CNS15"] + w["CNS16"] + w["CNS20"], cars=int(road[2]), lanes=int(road[3]),
            outline=[[round(v, 3) for v in local(*p)] for p in ring],
        ))
    mine = [z for z in zones if z["inside"]]
    total = lambda years: sum(v["C000"] for k, v in years.items() if k.startswith(county))
    out = dict(
        name=city["name"], code=county, currency="$", land="acres", credit="U.S. Census Bureau, Federal Highway Administration", middle=[round(m, 5) for m in mid],
        jobs_growth=round((total(work) / total(earlier)) ** (1 / (YEAR - BEFORE)) - 1, 5),
        homes_growth=round((homes[county][0] / then[county][0]) ** (1 / 3) - 1, 5),
        zones=zones,
    )
    path = ROOT / f"data/cities/{slug}.json"
    path.write_text(json.dumps(out, separators=(",", ":")).replace('{"id"', '\n{"id"') + "\n")
    print(f"{path.name}: {len(mine)} neighborhoods and {len(zones) - len(mine)} around, {sum(z['people'] for z in mine):,} people, {sum(z['all_jobs'] for z in mine):,} jobs, jobs {out['jobs_growth']:+.2%} and homes {out['homes_growth']:+.2%} a year, {path.stat().st_size:,} bytes")

    if "--lots" in sys.argv:
        list_lots(slug, city["lots"], local, box)


def cut(line, lo, hi):
    """The parts of a line inside a box, a little longer than they need to be."""
    out, part = [], []
    for a, b in zip(line, line[1:]):
        if max(a[0], b[0]) < lo[0] or min(a[0], b[0]) > hi[0] or max(a[1], b[1]) < lo[1] or min(a[1], b[1]) > hi[1]:
            if part:
                out.append(part)
            part = []
        else:
            part = part or [a]
            part.append(b)
    return out + [part] if part else out


def list_lots(slug, c, local, box):
    """Every empty lot with its outline and the streets beside it, in metres from its middle."""
    print("streets", flush=True)
    lines = []
    for k in (2, 6, 8):  # interstates, highways and streets, in the most detail there is
        for f in layer(f"{STREETS}/{k}", where="1=1", outFields="NAME,MTFCC", geometryPrecision=6, step=2000, **box):
            # Ramps, alleys, driveways, tracks and paths are no address.
            if f["attributes"]["MTFCC"] in ("S1100", "S1200", "S1400"):
                name = (f["attributes"]["NAME"] or "").replace(",", " ")
                lines += [(name, f["attributes"]["MTFCC"], [local(*p) for p in path]) for path in f["geometry"]["paths"]]
    grid = collections.defaultdict(set)
    for i, (_, _, line) in enumerate(lines):
        for a, b in zip(line, line[1:]):
            for gx in range(math.floor(min(a[0], b[0]) * 4), math.floor(max(a[0], b[0]) * 4) + 1):
                for gy in range(math.floor(min(a[1], b[1]) * 4), math.floor(max(a[1], b[1]) * 4) + 1):
                    grid[gx, gy].add(i)
    print("empty lots", flush=True)
    rows = []
    near = CLOSE / 1000
    for use in ("homes", "shops"):
        classes = ",".join(f"'{k}'" for k in c[use])
        for f in layer(c["url"], where=f"{c['class']} IN ({classes}) AND {c['acres']}>={c['smallest']}", outFields=f"{c['id']},{c['acres']}", maxAllowableOffset=0.000005, geometryPrecision=7):
            ring = max((f.get("geometry") or {}).get("rings") or [[]], key=len)
            ring = [local(*p) for p in ring[:-1]]
            if len(ring) < 3:
                continue
            x, y = (round(sum(p[k] for p in ring) / len(ring), 3) for k in (0, 1))
            text = lambda line: " ".join(f"{(v - m) * 1000:.1f}" for p in line for v, m in zip(p, (x, y)))
            lo, hi = ([f(p[k] for p in ring) + d for k in (0, 1)] for f, d in ((min, -near), (max, near)))
            found = set().union(*(grid.get((gx, gy), ()) for gx in range(math.floor(lo[0] * 4), math.floor(hi[0] * 4) + 1) for gy in range(math.floor(lo[1] * 4), math.floor(hi[1] * 4) + 1)))
            # Nobody gets to build a driveway onto an interstate.
            streets = [f"{lines[i][0]}:{text(part)}" for i in sorted(found) if lines[i][1] != "S1100" for part in cut(lines[i][2], lo, hi)]
            rows.append((f["attributes"][c["id"]], use, round(f["attributes"][c["acres"]] * 0.404686, 4), x, y, text(ring), "|".join(streets)))
    place = ROOT / f"assets/cities/{slug}"
    place.mkdir(parents=True, exist_ok=True)
    with open(place / "lots.csv", "w", newline="") as f:
        csv.writer(f).writerows([("id", "use", "hectares", "x", "y", "outline", "streets"), *sorted(rows)])
    print(f"{len(rows)} empty lots in {place.relative_to(ROOT)}/lots.csv, for your own use")


main()
