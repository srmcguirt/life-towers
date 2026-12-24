# /// script
# requires-python = ">=3.11"
# dependencies = ["laspy[lazrs]>=2.5", "numpy", "pillow", "scipy", "shapely"]
# ///
"""Build the map package of a real place for the game.

    uv run tools/make_site.py            # writes assets/sites/deep-creek/

Everything comes from public services, and what is downloaded is kept in target/site-cache:

* streets, building outlines, water, shops: OpenStreetMap (ODbL, credit "OpenStreetMap contributors")
* aerial photo: USGS/USDA National Map orthoimagery (public domain)
* heights of ground, buildings and trees: USGS 3DEP laser scan, 2013 (public domain)
* outline of the plot: City of Chesapeake open data. The city's zoning layer is licensed
  CC BY-NC-ND; ask the city before selling anything that contains the plot outline.

Coordinates in the output are metres east (x) and north (y) of the origin.
"""
import concurrent.futures, hashlib, io, json, math, pathlib, time, urllib.parse, urllib.request
import laspy, numpy as np
from PIL import Image, ImageDraw
from scipy import ndimage
from shapely import LineString, Polygon, box
from shapely.geometry.polygon import orient
from shapely.ops import polygonize, unary_union

ROOT = pathlib.Path(__file__).resolve().parent.parent
CACHE = ROOT / "target/site-cache"
OUT = ROOT / "assets/sites/deep-creek"
ORIGIN = (36.7436, -76.3463)
HALF, NEAR = 1500.0, 380.0  # half the width of the map, and of the sharp photo in the middle
PARCEL = "0341003000130"
LIDAR = "https://s3-us-west-2.amazonaws.com/usgs-lidar-public/USGS_LPC_VA_Norfolk_2013_LAS_2015"
PHOTO = "https://imagery.nationalmap.gov/arcgis/rest/services/USGSNAIPPlus/ImageServer/exportImage"
# OpenStreetMap still has a house on the empty lot by the 7-Eleven. The aerial photo shows only trees.
GONE = [(66, -135)]
CITY = "https://gis.cityofchesapeake.net/mapping/rest/services/OpenData/OpenData/MapServer"

R = 6378137.0
K = 1 / math.cos(math.radians(ORIGIN[0]))  # Web Mercator metres per real metre here


def merc(lat, lon):
    return R * math.radians(lon), R * math.log(math.tan(math.pi / 4 + math.radians(lat) / 2))


MX, MY = merc(*ORIGIN)


def local(lat, lon):
    x, y = merc(lat, lon)
    return (x - MX) / K, (y - MY) / K


def fetch(url, data=None, tries=5):
    CACHE.mkdir(parents=True, exist_ok=True)
    f = CACHE / hashlib.sha256((url + (data or "")).encode()).hexdigest()[:24]
    if not f.exists():
        req = urllib.request.Request(url, data.encode() if data else None, {"User-Agent": "life-towers-game/0.1"})
        for wait in (2, 5, 15, 40, None)[-tries:]:
            try:
                f.write_bytes(urllib.request.urlopen(req, timeout=300).read())
                break
            except OSError as e:
                if wait is None:
                    raise
                print("trying again:", e, flush=True)
                time.sleep(wait)
    return f.read_bytes()


def photo(half, px, bands=None, tiles=4):
    """The aerial photo, asked for in tiles: the server gives up on big pictures."""
    out, side, step = Image.new("RGB", (px, px)), px // tiles, 2 * half * K / tiles

    def tile(at):
        i, j = at
        x, y = MX - half * K + i * step, MY + half * K - j * step
        q = dict(bbox=f"{x},{y-step},{x+step},{y}", bboxSR=3857, imageSR=3857, size=f"{side},{side}", format="png", f="image")
        if bands:
            q["bandIds"] = bands
        return at, Image.open(io.BytesIO(fetch(PHOTO + "?" + urllib.parse.urlencode(q)))).convert("RGB")

    with concurrent.futures.ThreadPoolExecutor(3) as pool:
        for (i, j), t in pool.map(tile, [(i, j) for i in range(tiles) for j in range(tiles)]):
            out.paste(t, (i * side, j * side))
    return out


def lidar():
    """All points of the scan inside the map: x, y in local metres, z in metres, class."""
    ept = json.loads(fetch(LIDAR + "/ept.json"))
    b, span = ept["bounds"], ept["span"]
    size = b[3] - b[0]
    deepest = max(0, round(math.log2(size / span / 1.1)))
    lo, hi = (MX - HALF * K, MY - HALF * K), (MX + HALF * K, MY + HALF * K)

    def overlaps(key):
        d, x, y, z = map(int, key.split("-"))
        s = size / 2**d
        return b[0] + x * s < hi[0] and b[0] + (x + 1) * s > lo[0] and b[1] + y * s < hi[1] and b[1] + (y + 1) * s > lo[1]

    nodes, todo, seen = {}, ["0-0-0-0"], set()
    while todo:
        page = todo.pop()
        seen.add(page)
        for key, n in json.loads(fetch(f"{LIDAR}/ept-hierarchy/{page}.json")).items():
            if int(key.split("-")[0]) > deepest or not overlaps(key):
                continue
            if n == -1:
                if key not in seen:
                    todo.append(key)
            elif n > 0:
                nodes[key] = n
    print(f"laser scan: {len(nodes)} tiles to depth {deepest}, {sum(nodes.values()):,} points", flush=True)

    def read(key):
        las = laspy.read(io.BytesIO(fetch(f"{LIDAR}/ept-data/{key}.laz")))
        x, y = (np.asarray(las.x) - MX) / K, (np.asarray(las.y) - MY) / K
        keep = (abs(x) < HALF) & (abs(y) < HALF)
        return np.stack([x[keep], y[keep], np.asarray(las.z)[keep], np.asarray(las.classification)[keep]], 1).astype(np.float32)

    with concurrent.futures.ThreadPoolExecutor(12) as pool:
        return np.concatenate(list(pool.map(read, nodes)))


def raster_index(x, y, n):
    c = 2 * HALF / n
    return np.clip(((HALF - y) / c).astype(int), 0, n - 1), np.clip(((x + HALF) / c).astype(int), 0, n - 1)


def fill(a):
    """Fill gaps with the nearest value."""
    i = ndimage.distance_transform_edt(np.isnan(a), return_distances=False, return_indices=True)
    return a[tuple(i)]


def area(p):
    return sum(x0 * y1 - x1 * y0 for (x0, y0), (x1, y1) in zip(p, p[1:] + p[:1])) / 2


def outline(points):
    p = [(round(x, 2), round(y, 2)) for x, y in points]
    if p[0] == p[-1]:
        p.pop()
    return p if area(p) > 0 else p[::-1]


def rivers(shores, local=local):
    """Rivers are mapped as many stretches of shore. Join them up, cut out the islands, and
    return plain outlines without holes."""
    def one(river):
        """Land between two rivers is not water, so every river is joined up on its own."""
        lines = {"outer": [], "inner": []}
        for role, m in river:
            run = []
            for q in m["geometry"] + [None]:
                if q:
                    run.append(local(q["lat"], q["lon"]))
                else:
                    if len(run) > 1:
                        lines["inner" if role == "inner" else "outer"].append(LineString(run))
                    run = []
        area_of = lambda role: unary_union(list(polygonize(unary_union(lines[role])))) if lines[role] else Polygon()
        return area_of("outer").difference(area_of("inner"))

    whole = unary_union([one(river) for river in shores]).intersection(box(-HALF, -HALF, HALF, HALF))
    out, todo = [], [g for g in getattr(whole, "geoms", [whole]) if g.geom_type == "Polygon" and g.area > 30]
    while todo:
        g = todo.pop()
        if g.interiors:
            x = g.interiors[0].centroid.x
            for side in (box(-HALF, -HALF, x, HALF), box(x, -HALF, HALF, HALF)):
                part = g.intersection(side)
                todo += [q for q in getattr(part, "geoms", [part]) if q.geom_type == "Polygon" and q.area > 1]
        else:
            ring = list(orient(g.simplify(0.4)).exterior.coords)[:-1]
            out.append([(round(a, 1), round(b, 1)) for a, b in ring])
    return out


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    photo(HALF, 4000).save(OUT / "wide.jpg", quality=88)
    photo(NEAR, 4000).save(OUT / "near.jpg", quality=90)

    pts = lidar()
    n = int(2 * HALF)  # one cell a metre
    x, y, z, c = pts.T
    r, q = raster_index(x, y, n)
    print("classes", dict(zip(*np.unique(c, return_counts=True))))
    ground = np.full((n, n), np.nan, np.float32)
    g = c == 2
    order = np.argsort(-z[g])
    ground[r[g][order], q[g][order]] = z[g][order]  # the lowest point wins
    ground = ndimage.gaussian_filter(fill(ground), 2)
    keep = (c != 7) & (c != 18) & (z - ground[r, q] < 45)
    x, y, z, c, r, q = (a[keep] for a in (x, y, z, c, r, q))
    above = z - ground[r, q]
    order = np.argsort(above)
    top = np.zeros((n, n), np.float32)
    top[r[order], q[order]] = above[order]

    west, south, east, north = -HALF, -HALF, HALF, HALF
    corner = lambda ex, no: (ORIGIN[0] + no / 111132.0, ORIGIN[1] + ex / (111320.0 * math.cos(math.radians(ORIGIN[0]))))
    (s, w), (nn, e) = corner(west, south), corner(east, north)
    box = f"({s:.5f},{w:.5f},{nn:.5f},{e:.5f})"
    kinds = ['way["building"]', 'relation["building"]', 'way["highway"]', 'way["natural"="water"]', 'relation["natural"="water"]', 'way["waterway"]', 'nwr["shop"]', 'nwr["amenity"]', 'nwr["office"]']
    query = "[out:json][timeout:120];(" + "".join(k + box + ";" for k in kinds) + ");out geom;"
    osm = json.loads(fetch("https://overpass-api.de/api/interpreter", "data=" + urllib.parse.quote(query)))["elements"]

    footprint = Image.new("L", (n, n))
    pen = ImageDraw.Draw(footprint)
    buildings, roads, shores, places = [], [], [], []
    for el in osm:
        t = el.get("tags", {})
        rings = [el["geometry"]] if "geometry" in el else [m["geometry"] for m in el.get("members", []) if m.get("role") == "outer" and "geometry" in m]
        rings = [[local(p["lat"], p["lon"]) for p in ring if p] for ring in rings]
        rings = [ring for ring in rings if len(ring) > 1]
        name = t.get("name")
        what = t.get("shop") or t.get("amenity") or t.get("office")
        if what and name:
            at = local(el["lat"], el["lon"]) if "lat" in el else tuple(np.mean(rings[0], 0)) if rings else None
            if at and max(map(abs, at)) < HALF:
                places.append(dict(name=name, what=what, at=[round(v, 1) for v in at]))
        if "building" in t:
            for ring in rings:
                p = outline(ring) if len(ring) > 3 else []
                if p and any(abs(np.mean([a for a, _ in p]) - x) < 4 and abs(np.mean([b for _, b in p]) - y) < 4 for x, y in GONE):
                    continue
                if len(p) < 3 or max(abs(v) for a in p for v in a) > HALF or area(p) < 12:
                    continue
                mask = Image.new("L", (n, n))
                ImageDraw.Draw(mask).polygon([((a + HALF), (HALF - b)) for a, b in p], fill=1)
                x0, x1 = int(min(a for a, _ in p) + HALF), int(max(a for a, _ in p) + HALF) + 2
                y0, y1 = int(HALF - max(b for _, b in p)), int(HALF - min(b for _, b in p)) + 2
                m = np.asarray(mask.crop((x0, y0, x1, y1)), bool)
                inner = ndimage.binary_erosion(m) if area(p) > 60 else m
                inner = inner if inner.any() else m
                h = top[max(y0, 0):y1, max(x0, 0):x1][inner[: n - y0, : n - x0]]
                h = h[h > 1.8]
                seen = len(h) > 0.35 * inner.sum()
                # Eaves and ridge. Buildings newer than the scan get the usual height for their size.
                ridge = float(np.percentile(h, 92)) if seen else 5.0 if area(p) < 400 else 6.5
                eaves = float(np.percentile(h, 25)) if seen else 3.0 if area(p) < 400 else 6.5
                # Branches over a small house are not its roof.
                if area(p) < 450 and ridge > 9.5:
                    ridge = max(5.5, min(eaves + 2.5, 8.5)) if eaves < 7 else 6.0
                    eaves = min(eaves, ridge - 2)
                ridge = min(ridge, 22.0)
                pitched = ridge - eaves > 0.9 and area(p) < 900
                buildings.append(dict(outline=p, eaves=round(max(2.4, eaves * 0.95) if pitched else ridge, 1), ridge=round(ridge, 1), kind=t["building"], name=name, scanned=bool(seen)))
                pen.polygon([((a + HALF), (HALF - b)) for a, b in p], fill=1)
        elif "highway" in t:
            for ring in rings:
                roads.append(dict(line=[(round(a, 1), round(b, 1)) for a, b in ring], kind=t["highway"], name=name, lanes=int(t["lanes"]) if t.get("lanes", "").isdigit() else None))
        elif t.get("natural") == "water":
            shores.append([(m.get("role", "outer"), m) for m in el.get("members", [el]) if "geometry" in m])

    # Trees: the peaks of what stands above the ground and is not a building.
    near = np.asarray(photo(HALF, 3000, "3,0,1"), np.float32)
    green = (near[..., 0] - near[..., 1]) / (near[..., 0] + near[..., 1] + 1)
    built = ndimage.binary_dilation(np.asarray(footprint, bool), iterations=2)
    canopy = np.where(built, 0, top)
    smooth = ndimage.gaussian_filter(canopy, 1.0)
    peak = (smooth == ndimage.maximum_filter(smooth, 7)) & (smooth > 3.0) & (green > 0.02)
    # A crown is more than a stray point: bushes, wires and birds are left out.
    peak &= ndimage.uniform_filter((canopy > 2.0).astype(np.float32), 5) > 0.45
    trees = []
    for a, b in zip(*np.nonzero(peak)):
        ex, no = b + 0.5 - HALF, HALF - a - 0.5
        trees.append([round(ex, 1), round(no, 1), round(float(canopy[max(a - 1, 0):a + 2, max(b - 1, 0):b + 2].max()), 1)])

    q = urllib.parse.urlencode(dict(where=f"MAP_PARCEL='{PARCEL}'", outFields="CALCACREAGE", returnGeometry="true", outSR=4326, f="geojson"))
    plot = json.loads(fetch(f"{CITY}/15/query?{q}"))["features"][0]
    plot = outline([local(lat, lon) for lon, lat in plot["geometry"]["coordinates"][0]])

    step = 10
    level = ground - np.median(ground)
    water = rivers(shores)
    data = dict(half=HALF, near=NEAR, plot=plot, buildings=buildings, roads=roads, water=water, places=places, trees=trees,
                ground=dict(step=step, cells=n // step, height=[round(float(v), 1) for v in level[step // 2::step, step // 2::step].ravel()]))
    (OUT / "map.json").write_text(json.dumps(data, separators=(",", ":")))
    known = [b for b in buildings if b["scanned"]]
    print(f"{len(buildings)} buildings ({len(known)} measured), {len(roads)} roads, {len(water)} waters, {len(places)} places, {len(trees)} trees, plot {area(plot)/4046.86:.2f} acres")
    print("ground from", level.min(), "to", level.max())
    for b in buildings:
        mx, my = np.mean(b["outline"], 0)
        if abs(mx) < 90 and -190 < my < 30 and area(b["outline"]) > 300:
            print("near the school:", round(mx), round(my), round(area(b["outline"]) * 10.764), "sq ft", b["eaves"], b["ridge"], b["kind"], b["name"])


if __name__ == "__main__":
    main()
