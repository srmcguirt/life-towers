# /// script
# requires-python = ">=3.11"
# dependencies = ["laspy[lazrs]>=2.5", "numpy", "pillow", "pyproj", "rasterio", "scipy", "shapely"]
# ///
"""Build the map package of a place in Auckland, New Zealand.

    uv run tools/make_site_nz.py            # writes assets/sites/auckland-new-lynn/

It writes the same map.json and photos as make_site.py, and lots.json beside them: every plot of
land in the square with its size, its official zone and how much of it is built on.

Everything comes from public services, and what is downloaded is kept in target/site-cache:

* plots and building outlines: Toitu Te Whenua Land Information New Zealand (LINZ), CC BY 4.0
* heights of ground, buildings and trees: Auckland laser scan of 2024, by way of LINZ, CC BY 4.0
* aerial photo: Auckland 0.075 m urban photos of 2024-2025, by way of LINZ, CC BY 4.0
* zones: Auckland Unitary Plan, Auckland Council, CC BY 4.0. The council calls it indicative only.
* streets, water, shops: OpenStreetMap (ODbL, credit "OpenStreetMap contributors")

Coordinates in map.json and lots.json are metres east (x) and north (y) of the origin, along the
New Zealand grid (NZTM), which is within 0.04% of true metres. Heights are above the sea.
"""
import concurrent.futures, datetime, json, os, urllib.error, urllib.parse
import numpy as np, rasterio
from PIL import Image, ImageDraw
from pyproj import Transformer
from rasterio.enums import Resampling
from rasterio.windows import from_bounds
from scipy import ndimage
from shapely import STRtree, make_valid, transform
from shapely.geometry import box, shape

from make_site import ROOT, area, fetch, fill, outline, rivers

OUT = ROOT / "assets/sites/auckland-new-lynn"
NAME = "New Lynn, Auckland"
PLOT = "Lot 2 DP 481130"  # an empty lot of 2.9 hectares in the town center
ORIGIN = (-36.91172, 174.68352)
HALF, NEAR = 1500.0, 380.0
SEA = -0.55  # where the game draws water that has no level of its own

LINZ = "https://services.arcgis.com/xdsHIIxuCWByZiCB/arcgis/rest/services"
PARCELS = f"{LINZ}/LINZ_NZ_Primary_Parcels/FeatureServer/0"
OUTLINES = f"{LINZ}/LINZ_NZ_Building_Outlines/FeatureServer/0"
ZONES = "https://services1.arcgis.com/n4yPwebTjJCmXB6W/arcgis/rest/services/Unitary_Plan_Base_Zone/FeatureServer/0"
PHOTO = "https://nz-imagery.s3.ap-southeast-2.amazonaws.com/auckland/auckland_2024_0.075m/rgb/2193/"
HEIGHTS = [f"https://nz-elevation.s3.ap-southeast-2.amazonaws.com/auckland/auckland-part-{k}_2024/{{}}_1m/2193/" for k in (1, 2)]
# The first of these that answers is used. They all serve the same OpenStreetMap data.
OVERPASS = ["https://overpass-api.de/api/interpreter", "https://overpass.private.coffee/api/interpreter", "https://maps.mail.ru/osm/tools/overpass/api/interpreter"]

GRID = Transformer.from_crs(4326, 2193, always_xy=True)
EAST, NORTH = GRID.transform(ORIGIN[1], ORIGIN[0])
SQUARE = box(-HALF, -HALF, HALF, HALF)


def local(lat, lon):
    x, y = GRID.transform(lon, lat)
    return x - EAST, y - NORTH


def features(layer):
    """Everything of a map layer that touches the square, with outlines in local metres."""
    (w, s), (e, n) = (GRID.transform(EAST + k * HALF, NORTH + k * HALF, direction="INVERSE") for k in (-1.02, 1.02))
    out = []
    while True:
        q = dict(f="geojson", where="1=1", geometry=f"{w:.6f},{s:.6f},{e:.6f},{n:.6f}", geometryType="esriGeometryEnvelope", inSR=4326, outSR=4326,
                 spatialRel="esriSpatialRelIntersects", outFields="*", orderByFields="OBJECTID", resultOffset=len(out), resultRecordCount=2000)
        page = json.loads(fetch(layer + "/query", urllib.parse.urlencode(q)))
        if "features" not in page:
            raise RuntimeError(f"{layer}: {page}")
        out += page["features"]
        if not page["features"] or not (page.get("exceededTransferLimit") or page.get("properties", {}).get("exceededTransferLimit")):
            break
    move = lambda c: np.stack(GRID.transform(c[:, 0], c[:, 1]), 1) - (EAST, NORTH)
    return [(f["properties"], make_valid(transform(shape(f["geometry"]), move))) for f in out if f["geometry"]]


def sheets(half, scale):
    """Names of the New Zealand map sheets that cover the square."""
    rows = ["AS", "AT", "AU", "AV", "AW", "AX", "AY", "AZ"] + [a + b for a in "BC" for b in "ABCDEFGHJKLMNPQRSTUVWXYZ"]
    w, h, n = 480 * scale // 1000, 720 * scale // 1000, 50000 // scale
    span = lambda a, b, size: range(int(a // size), int(b // size) + 1)
    for c in span(EAST - half - 1492000, EAST + half - 1492000, w):
        for r in span(6234000 - NORTH - half, 6234000 - NORTH + half, h):
            yield f"{rows[r // n]}{21 + c // n}_{scale}_{r % n + 1:02d}{c % n + 1:02d}"


def raster(folders, half, scale, px, bands):
    """The square cut out of map sheets that are read over the network, `px` cells wide."""
    cell = 2 * half / px
    x0, y1 = EAST - half, NORTH + half
    heights = bands == [1]
    out = np.full((px, px), np.nan, np.float32) if heights else np.zeros((px, px, len(bands)), np.uint8)

    def read(job):
        folder, sheet = job
        try:
            with rasterio.open(f"/vsicurl/{folder}{sheet}.tiff") as f:
                b = f.bounds
                c0, c1 = (int(np.clip(round((x - x0) / cell), 0, px)) for x in (b.left, b.right))
                r0, r1 = (int(np.clip(round((y1 - y) / cell), 0, px)) for y in (b.top, b.bottom))
                if c0 >= c1 or r0 >= r1:
                    return None
                part = from_bounds(x0 + c0 * cell, y1 - r1 * cell, x0 + c1 * cell, y1 - r0 * cell, f.transform)
                a = f.read(bands, window=part, out_shape=(len(bands), r1 - r0, c1 - c0), resampling=Resampling.average, masked=heights)
                return r0, r1, c0, c1, a[0].astype(np.float32).filled(np.nan) if heights else a.transpose(1, 2, 0)
        except rasterio.errors.RasterioIOError as e:
            # Each scan covers only part of the city, so a sheet may be in one folder and not the other.
            if "404" in str(e) or "does not exist" in str(e):
                return None
            raise

    with concurrent.futures.ThreadPoolExecutor(12) as pool:
        for got in pool.map(read, [(f, s) for f in folders for s in sheets(half, scale)]):
            if got:
                r0, r1, c0, c1, a = got
                hole = out[r0:r1, c0:c1]
                empty = np.isnan(hole) if heights else ~hole.any(2)
                hole[empty] = a[empty]
    gaps = np.isnan(out).mean() if heights else (~out.any(2)).mean()
    print(f"{px} x {px} cells, {100 * gaps:.2f}% empty", flush=True)
    if gaps > 0.02:
        raise RuntimeError("too much of the square is missing")
    return out


def streets():
    (w, s), (e, n) = (GRID.transform(EAST + k * HALF, NORTH + k * HALF, direction="INVERSE") for k in (-1, 1))
    where = f"({s:.5f},{w:.5f},{n:.5f},{e:.5f})"
    kinds = ['way["highway"]', 'way["natural"="water"]', 'relation["natural"="water"]', 'nwr["shop"]', 'nwr["amenity"]', 'nwr["office"]']
    query = "data=" + urllib.parse.quote("[out:json][timeout:120];(" + "".join(k + where + ";" for k in kinds) + ");out geom;")
    for url in OVERPASS:
        try:
            got = json.loads(fetch(url, query, tries=1))
            return got["elements"], got["osm3s"]["timestamp_osm_base"]
        except (OSError, ValueError, KeyError) as e:
            print("no streets from", url, e, flush=True)
    raise RuntimeError("no OpenStreetMap server answered")


def pieces(g, least):
    return [p for p in getattr(g, "geoms", [g]) if p.geom_type == "Polygon" and p.area > least]


def height_of(ring, top, n):
    """Eaves and ridge of a building from what stands above the ground inside its outline."""
    x0, x1 = int(min(a for a, _ in ring) + HALF), int(max(a for a, _ in ring) + HALF) + 2
    y0, y1 = int(HALF - max(b for _, b in ring)), int(HALF - min(b for _, b in ring)) + 2
    x0, y0, x1, y1 = max(x0, 0), max(y0, 0), min(x1, n), min(y1, n)
    mask = Image.new("L", (x1 - x0, y1 - y0))
    ImageDraw.Draw(mask).polygon([(a + HALF - x0, HALF - b - y0) for a, b in ring], fill=1)
    m = np.asarray(mask, bool)
    inner = ndimage.binary_erosion(m) if area(ring) > 60 else m
    inner = inner if inner.any() else m
    h = top[y0:y1, x0:x1][inner]
    h = h[h > 1.8]
    seen = len(h) > 0.35 * inner.sum()
    small = area(ring) < 400
    # A building that the scan did not see gets the usual height for its size.
    ridge = float(np.percentile(h, 92)) if seen else 5.0 if small else 6.5
    eaves = float(np.percentile(h, 25)) if seen else 3.0 if small else 6.5
    # Branches over a small house are not its roof.
    if area(ring) < 250 and ridge > 9.5:
        ridge = max(5.5, min(eaves + 2.5, 8.5)) if eaves < 7 else 6.0
        eaves = min(eaves, ridge - 2)
    pitched = ridge - eaves > 0.9 and area(ring) < 900
    return round(max(2.4, eaves * 0.95) if pitched else ridge, 1), round(ridge, 1), bool(seen)


def main():
    os.environ.update(GDAL_DISABLE_READDIR_ON_OPEN="EMPTY_DIR", GDAL_HTTP_TIMEOUT="60", GDAL_HTTP_MAX_RETRY="4", GDAL_HTTP_USERAGENT="life-towers-game/0.1")
    OUT.mkdir(parents=True, exist_ok=True)
    n = int(2 * HALF)  # one cell a metre
    for name, half, quality in (("wide", HALF, 88), ("near", NEAR, 90)):
        Image.fromarray(raster([PHOTO], half, 1000, 4000, [1, 2, 3])).save(OUT / f"{name}.jpg", quality=quality)
    ground = ndimage.gaussian_filter(fill(raster([f.format("dem") for f in HEIGHTS], HALF, 10000, n, [1])), 2)
    surface = raster([f.format("dsm") for f in HEIGHTS], HALF, 10000, n, [1])
    top = np.clip(np.nan_to_num(surface - ground), 0, 200)

    parcels, outlines, zones = features(PARCELS), features(OUTLINES), features(ZONES)
    osm, asof = streets()
    fields = json.loads(fetch(ZONES + "?f=json"))["fields"]
    names = {f["name"]: {c["code"]: c["name"] for c in f["domain"]["codedValues"]} for f in fields if (f.get("domain") or {}).get("codedValues")}

    # What stands there.
    footprint = Image.new("L", (n, n))
    pen = ImageDraw.Draw(footprint)
    buildings, standing = [], []
    for b, g in outlines:
        for p in pieces(g, 12):
            ring = outline(p.exterior.coords)
            if max(abs(v) for q in ring for v in q) > HALF:
                continue
            eaves, ridge, seen = height_of(ring, top, n)
            use = (b["use_"] or "").strip().lower()
            buildings.append(dict(outline=ring, eaves=eaves, ridge=ridge, kind=use if use and use != "unknown" else "yes", name=(b["name"] or "").strip() or None, scanned=seen))
            standing.append(p)
            pen.polygon([(x + HALF, HALF - y) for x, y in ring], fill=1)

    # Streets, water and shops.
    roads, places, water, level = [], [], [], []
    for el in osm:
        t = el.get("tags", {})
        rings = [el["geometry"]] if "geometry" in el else [m["geometry"] for m in el.get("members", []) if m.get("role") == "outer" and "geometry" in m]
        rings = [r for r in ([local(p["lat"], p["lon"]) for p in ring if p] for ring in rings) if len(r) > 1]
        what = t.get("shop") or t.get("amenity") or t.get("office")
        if what and t.get("name"):
            at = local(el["lat"], el["lon"]) if "lat" in el else tuple(np.mean(rings[0], 0)) if rings else None
            if at and max(map(abs, at)) < HALF:
                places.append(dict(name=t["name"], what=what, at=[round(float(v), 1) for v in at]))
        if "highway" in t and t.get("area") != "yes":
            for ring in rings:
                roads.append(dict(line=[(round(a, 1), round(b, 1)) for a, b in ring], kind=t["highway"], name=t.get("name"), lanes=int(t["lanes"]) if t.get("lanes", "").isdigit() else None))
        elif t.get("natural") == "water":
            shores = [(m.get("role", "outer"), m) for m in el.get("members", [el]) if "geometry" in m]
            for ring in rivers([shores], local):
                mask = Image.new("L", (n, n))
                ImageDraw.Draw(mask).polygon([(x + HALF, HALF - y) for x, y in ring], fill=1)
                wet = ground[np.asarray(mask, bool)]
                if len(wet):
                    water.append(ring)
                    level.append(round(max(SEA, float(np.percentile(wet, 10))), 2))

    # Trees: the peaks of what stands above the ground, is green and is not a building.
    photo = np.asarray(Image.open(OUT / "wide.jpg").resize((n, n), Image.Resampling.BOX), np.float32)
    leafy = ndimage.uniform_filter((2 * photo[..., 1] - photo[..., 0] - photo[..., 2]) / (photo.sum(2) + 1), 5) > 0.02
    built = ndimage.binary_dilation(np.asarray(footprint, bool), iterations=2)
    canopy = np.where(built, 0, top)
    smooth = ndimage.gaussian_filter(canopy, 1.0)
    peak = (smooth == ndimage.maximum_filter(smooth, 7)) & (smooth > 3.0) & (smooth < 45) & leafy
    peak &= ndimage.uniform_filter((canopy > 2.0).astype(np.float32), 5) > 0.45
    trees = [[b + 0.5 - HALF, HALF - a - 0.5, round(float(canopy[max(a - 1, 0):a + 2, max(b - 1, 0):b + 2].max()), 1)] for a, b in zip(*np.nonzero(peak))]

    # Every plot of land, with its zone and how much of it is built on.
    zone_tree, built_tree = STRtree([g for _, g in zones]), STRtree(standing)
    lots = []
    for p, g in parcels:
        middle = g.representative_point()
        if p["parcel_intent"] != "Fee Simple Title" or not SQUARE.contains(middle):
            continue
        zone = next((int(zones[k][0]["ZONE"]) for k in zone_tree.query(middle, predicate="within")), None)
        cover = sum(standing[k].intersection(g).area for k in built_tree.query(g)) / g.area
        action = (p["statutory_actions"] or "").strip()
        lots.append(dict(id=p["id"], legal=p["appellation"], m2=round(g.area), zone=zone, built=round(min(cover, 1), 3), reserve="reserve" in action.lower(), titles=len([t for t in (p["titles"] or "").split(",") if t.strip()]),
                         outline=[outline(q.exterior.coords) for q in pieces(g, 1)]))
    plot = next(l for l in lots if l["legal"] == PLOT)
    used = sorted({l["zone"] for l in lots if l["zone"] is not None} | {int(z["ZONE"]) for z, _ in zones})
    group = {int(z["ZONE"]): int(z["GROUPZONE"]) for z, _ in zones if z["GROUPZONE"] is not None}

    credit = "Map: Land Information New Zealand, Auckland Council (CC BY 4.0), OpenStreetMap contributors"
    data = dict(name=NAME, credit=credit, half=HALF, near=NEAR, middle=ORIGIN, drive_left=True, plot=plot["outline"][0], buildings=buildings, roads=roads, water=water, water_level=level, places=places, trees=trees,
                ground=dict(step=10, cells=n // 10, height=[round(float(v), 1) for v in ground[5::10, 5::10].ravel()]))
    (OUT / "map.json").write_text(json.dumps(data, separators=(",", ":"), ensure_ascii=False))
    today = datetime.date.today().isoformat()
    sources = [
        dict(what="lots", by="Toitū Te Whenua Land Information New Zealand", name="NZ Primary Parcels", url=PARCELS, license="CC BY 4.0", loaded=today),
        dict(what="buildings", by="Toitū Te Whenua Land Information New Zealand", name="NZ Building Outlines", url=OUTLINES, license="CC BY 4.0", loaded=today),
        dict(what="zones", by="Auckland Council", name="Auckland Unitary Plan base zone (indicative only)", url=ZONES, license="CC BY 4.0", loaded=today),
        dict(what="heights", by="Auckland Council, Regional Software Holdings and Land Information New Zealand", name="Auckland LiDAR 1m DEM and DSM (2024)", url="https://nz-elevation.s3.ap-southeast-2.amazonaws.com/", license="CC BY 4.0", loaded=today),
        dict(what="photo", by="Auckland Council, Aerial Surveys and Land Information New Zealand", name="Auckland 0.075m Urban Aerial Photos (2024-2025)", url=PHOTO, license="CC BY 4.0", loaded=today),
        dict(what="streets, water and places", by="OpenStreetMap contributors", name="OpenStreetMap", url="https://www.openstreetmap.org/copyright", license="ODbL 1.0", loaded=asof[:10]),
    ]
    book = dict(place=NAME, middle=ORIGIN, units="metres east and north of the middle; areas in square metres", plot=PLOT, sources=sources,
                zones=[dict(code=c, name=names["ZONE"].get(c), group=names.get("GROUPZONE", {}).get(group.get(c))) for c in used],
                zone_areas=[dict(code=int(z["ZONE"]), outline=outline(q.exterior.coords)) for z, g in zones for q in pieces(g.intersection(SQUARE), 1)], lots=lots)
    (OUT / "lots.json").write_text(json.dumps(book, separators=(",", ":"), ensure_ascii=False))

    print(f"{len(buildings)} buildings ({sum(b['scanned'] for b in buildings)} measured), {len(roads)} roads, {len(water)} waters at {sorted(set(level))}, {len(places)} places, {len(trees)} trees")
    print(f"{len(lots)} lots, {sum(l['zone'] is None for l in lots)} without a zone; ground from {ground.min():.1f} to {ground.max():.1f}")
    print("plot:", plot["m2"], "square metres,", names["ZONE"][plot["zone"]], "built", plot["built"], "ground", ground[n // 2, n // 2])


if __name__ == "__main__":
    main()
