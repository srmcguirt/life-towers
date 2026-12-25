# /// script
# requires-python = ">=3.11"
# ///
"""Build the city file that the city engine runs on, for any county or town in the United States.

The file itself is not American: distances are metric, and it names its own currency, the unit
land is sold in, and whom to credit. A city elsewhere needs another tool that writes the same
fields from that country's census.

    python3 tools/make_city.py chesapeake-va          # writes data/cities/chesapeake-va.json
    python3 tools/make_city.py chesapeake-va --lots   # also writes the empty lots, for your own use

A new city needs only a file in tools/cities/. With a `place` in it, the city is the block groups
where at least 40% of the people and jobs are inside the limits of that town, and only lots inside those
limits are listed. Without one it is the whole county. Growth is always the county's: a few years of
building in a small town say little about the next thirty. Everything but the lots is made by the US
government and free of copyright, and what is downloaded is kept in target/city-cache:

* neighborhoods: census block groups (Census Bureau, TIGERweb)
* people, homes, income: American Community Survey, 2020-24
* jobs by trade, and where workers live: LEHD LODES 8, 2024, and 2014 for growth
* cars a day and lanes of the main roads: FHWA Highway Performance Monitoring System
* limits of a town, which are only drawn: Census Bureau, TIGERweb
* streets beside the empty lots: Census Bureau, TIGERweb

Neighborhoods up to 8 km outside are included, because people cross the line to work
and shop, as long as they are in the same state.
Coordinates in the output are kilometres east (x) and north (y) of the middle of the city.
"""
import collections, concurrent.futures, csv, gzip, hashlib, io, json, math, pathlib, sys, time, tomllib, urllib.parse, urllib.request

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


def fetch(url, data=None, waits=(2, 5, 15)):
    CACHE.mkdir(parents=True, exist_ok=True)
    body = urllib.parse.urlencode(data).encode() if data else None
    f = CACHE / hashlib.sha256(url.encode() + (body or b"")).hexdigest()[:24]
    if not f.exists():
        req = urllib.request.Request(url, body, {"User-Agent": "life-towers-game/0.1"})
        for wait in (*waits, None):
            try:
                got = urllib.request.urlopen(req, timeout=300).read()
                # Map services say so in an ordinary answer when they are too busy. Never keep that.
                if got.lstrip().startswith(b'{"error"'):
                    raise OSError(got[:200].decode(errors="replace"))
                f.write_bytes(got)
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


def by_number(url, step=200, only=None, **q):
    """The same, for maps too large to be read page by page: first the numbers of the features, then
    the features themselves, a few at a time. `only` is asked in that second step."""
    ids = {k: q.pop(k) for k in ("where", "geometry", "geometryType", "inSR", "spatialRel") if k in q}
    got = json.loads(fetch(url + "/query", dict(ids, f="json", returnIdsOnly="true")))
    if "error" in got:
        sys.exit(f"{url}: {got['error']}")
    all = sorted(got.get("objectIds") or [])
    if only:
        q["where"] = only

    def ask(part):
        try:
            waits = (2,) if len(part) > 1 else (2, 5, 15)
            got = json.loads(fetch(url + "/query", dict(q, f="json", outSR=4326, objectIds=",".join(map(str, part))), waits))
            return got["features"]
        except OSError:
            # Some services give up on a page, but not on its halves.
            if len(part) == 1:
                raise
            half = len(part) // 2
            return ask(part[:half]) + ask(part[half:])

    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        pages = list(pool.map(ask, [all[k:k + step] for k in range(0, len(all), step)]))
    return [f for page in pages for f in page]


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


def in_town(state, place):
    """Block groups with much of their people and jobs inside a town. A growing town covers parts of many."""
    text = lambda url: csv.DictReader(io.StringIO(gzip.decompress(fetch(url)).decode()))
    s = state.lower()
    town = {row["tabblk2020"] for row in text(f"https://lehd.ces.census.gov/data/lodes/LODES8/{s}/{s}_xwalk.csv.gz") if row["stplc"] == place}
    here, all = collections.Counter(), collections.Counter()
    for kind, key in (("wac", "w_geocode"), ("rac", "h_geocode")):
        for row in text(LODES.format(s=s, k=kind, y=YEAR)):
            block, n = row[key], int(row["C000"])
            all[block[:12]] += n
            here[block[:12]] += n * (block in town)
    return {k for k, n in here.items() if n >= 0.4 * all[k]}


def within(p, rings):
    """Is a point inside an outline with holes?"""
    hit = False
    for ring in rings:
        for a, b in zip(ring, ring[1:]):
            if (a[1] > p[1]) != (b[1] > p[1]) and p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]):
                hit = not hit
    return hit


def turn(ring):
    """The area of an outline in km2. Below zero when it runs clockwise, as the outside of a town does and a hole in it does not."""
    return sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(ring, ring[1:])) / 2


def simple(line, off):
    """The same line with fewer points, nowhere further than `off` from where it was."""
    if len(line) < 3:
        return line
    if line[0] == line[-1]:  # an outline: from its first point to the one furthest away, and back
        k = max(range(len(line)), key=lambda k: math.dist(line[0], line[k]))
        return simple(line[: k + 1], off) + simple(line[k:], off)[1:] if 0 < k < len(line) - 1 else line
    a, b = line[0], line[-1]
    away = lambda p: abs((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])) / math.dist(a, b)
    k = max(range(1, len(line) - 1), key=lambda k: away(line[k]))
    return simple(line[: k + 1], off) + simple(line[k:], off)[1:] if away(line[k]) > off else [a, b]


def main():
    slug = sys.argv[1]
    city = tomllib.loads((ROOT / f"tools/cities/{slug}.toml").read_text())
    county, state = city["county"], city["state"]
    place = city.get("place")
    town = in_town(state, county[:2] + place) if place else None
    ours = (lambda code: code in town) if place else (lambda code: code.startswith(county))
    base = layer(TIGER + "/10", where=f"STATE='{county[:2]}'" if place else f"STATE='{county[:2]}' AND COUNTY='{county[2:]}'", outFields="GEOID,CENTLAT,CENTLON", returnGeometry="false")
    base = [f for f in base if ours(f["attributes"]["GEOID"])]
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
        inside = ours(code)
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
    # The land of a town goes further than its neighborhoods: it has a part of others too.
    limits = []
    if place:
        found = [f for k in (28, 30) for f in layer(f"{TIGER}/{k}", where=f"GEOID='{county[:2]}{place}'", outFields="GEOID", geometryPrecision=6)]
        limits = [[local(*p) for p in ring] for ring in found[0]["geometry"]["rings"]]
    # As fine as the game's map can show, and finer for the small patches a growing town takes in.
    wide = max((max(v) - min(v) for v in zip(*(p for ring in limits for p in ring))), default=0)
    fine = lambda ring: min(wide / 800, 0.05 * math.sqrt(abs(turn(ring))))
    out = dict(
        name=city["name"], code=county[:2] + place if place else county, currency="$", land="acres", credit="U.S. Census Bureau, Federal Highway Administration", middle=[round(m, 5) for m in mid],
        jobs_growth=round((total(work) / total(earlier)) ** (1 / (YEAR - BEFORE)) - 1, 5),
        homes_growth=round((homes[county][0] / then[county][0]) ** (1 / 3) - 1, 5),
        **(dict(limits=[[[round(v, 3) for v in p] for p in ring] for ring in (simple(ring, fine(ring)) for ring in limits if turn(ring) < 0) if len(ring) > 3]) if place else {}),
        zones=zones,
    )
    path = write_city(slug, out)
    print(f"{path.name}: {len(mine)} neighborhoods and {len(zones) - len(mine)} around, {sum(z['people'] for z in mine):,} people, {sum(z['all_jobs'] for z in mine):,} jobs, jobs {out['jobs_growth']:+.2%} and homes {out['homes_growth']:+.2%} a year, {path.stat().st_size:,} bytes")

    if "--lots" in sys.argv:
        list_lots(slug, city["lots"], local, box, limits)


def write_city(slug, out):
    """The city's file. Lots are measured from its middle, so a list from before that moved is wrong."""
    path = ROOT / f"data/cities/{slug}.json"
    if "--lots" not in sys.argv and path.exists() and json.loads(path.read_text())["middle"] != out["middle"]:
        print("The middle of the city has moved. Make its list of lots again too, with --lots.")
    path.write_text(json.dumps(out, separators=(",", ":")).replace('{"id"', '\n{"id"') + "\n")
    return path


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


def list_lots(slug, c, local, box, limits=None):
    """Every empty lot, and the streets around them."""
    print("streets", flush=True)
    lines = []
    for k in (2, 6, 8):  # interstates, highways and streets, in the most detail there is
        for f in layer(f"{STREETS}/{k}", where="1=1", outFields="NAME,MTFCC", geometryPrecision=6, step=2000, **box):
            # Ramps, alleys, driveways, tracks and paths are no address.
            if f["attributes"]["MTFCC"] in ("S1100", "S1200", "S1400"):
                name = (f["attributes"]["NAME"] or "").replace(",", " ")
                lines += [(name, f["attributes"]["MTFCC"], [local(*p) for p in path]) for path in f["geometry"]["paths"]]
    print("empty lots", flush=True)
    lots = []
    for use in ("homes", "shops"):
        for f in by_number(c["url"], where=c[use], only=c.get("only"), outFields=",".join(k for k in (c["id"], c.get("acres")) if k), maxAllowableOffset=0.000005, geometryPrecision=7):
            ring = max((f.get("geometry") or {}).get("rings") or [[]], key=len)
            ring = [local(*p) for p in ring[:-1]]
            if len(ring) < 3:
                continue
            # Without a figure of the city's own, the size comes from the outline.
            size = f["attributes"][c["acres"]] * 0.404686 if "acres" in c else abs(sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(ring, ring[1:] + ring[:1]))) * 50
            middle = [sum(p[k] for p in ring) / len(ring) for k in (0, 1)]
            if limits and (size < c["smallest"] * 0.404686 or not within(middle, limits)):
                continue
            lots.append((str(f["attributes"][c["id"]]).replace(",", " "), use, size, ring))
    write_lots(slug, lots, lines)


def write_lots(slug, lots, lines):
    """The list the game reads: each lot with its outline and the streets beside it, in metres from its middle."""
    grid = collections.defaultdict(set)
    for i, (_, _, line) in enumerate(lines):
        for a, b in zip(line, line[1:]):
            for gx in range(math.floor(min(a[0], b[0]) * 4), math.floor(max(a[0], b[0]) * 4) + 1):
                for gy in range(math.floor(min(a[1], b[1]) * 4), math.floor(max(a[1], b[1]) * 4) + 1):
                    grid[gx, gy].add(i)
    rows, near = {}, CLOSE / 1000
    for id, use, size, ring in lots:
        x, y = (round(sum(p[k] for p in ring) / len(ring), 3) for k in (0, 1))
        text = lambda line: " ".join(f"{(v - m) * 1000:.1f}" for p in line for v, m in zip(p, (x, y)))
        lo, hi = ([f(p[k] for p in ring) + d for k in (0, 1)] for f, d in ((min, -near), (max, near)))
        found = set().union(*(grid.get((gx, gy), ()) for gx in range(math.floor(lo[0] * 4), math.floor(hi[0] * 4) + 1) for gy in range(math.floor(lo[1] * 4), math.floor(hi[1] * 4) + 1)))
        # Nobody gets to build a driveway onto an interstate.
        streets = [f"{lines[i][0]}:{text(part)}" for i in sorted(found) if lines[i][1] != "S1100" for part in cut(lines[i][2], lo, hi)]
        rows[id] = (id, use, round(size, 4), x, y, text(ring), "|".join(streets))
    place = ROOT / f"assets/cities/{slug}"
    place.mkdir(parents=True, exist_ok=True)
    with open(place / "lots.csv", "w", newline="") as f:
        csv.writer(f).writerows([("id", "use", "hectares", "x", "y", "outline", "streets"), *(rows[k] for k in sorted(rows))])
    print(f"{len(rows)} empty lots in {place.relative_to(ROOT)}/lots.csv, for your own use")


if __name__ == "__main__":
    main()
