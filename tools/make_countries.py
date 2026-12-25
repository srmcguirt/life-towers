# /// script
# requires-python = ">=3.11"
# dependencies = ["openpyxl"]
# ///
"""Build `data/countries.csv`: what the game has to know about a country before it can make a city there.

    uv run tools/make_countries.py

The game makes cities by itself (`src/live/`). In the United States the government's counts say what
people earn in every town. Elsewhere it goes by what is usual in the country, from here. What is
downloaded is kept in target/country-cache:

* names, codes and currencies: GeoNames (CC BY 4.0)
* what people in the middle have to live on: World Bank, Poverty and Inequality Platform (CC BY 4.0). Where
  that is unknown, 35% of what the country makes per head, about as in rich countries where it is known. The column `guess` says so.
* prices, exchange rates, work and age: World Bank, World Development Indicators (CC BY 4.0), from the newest year
  that is known. Where prices are unknown, as is usual in countries that make as much per head: the richer the
  country, the dearer it is. Where the exchange rate is not known or old, the game counts in US dollars
* places that none of them knows, such as Taiwan and Guadeloupe, are taken to be like another place, listed below
* people in a household: United Nations, Household Size and Composition 2022 (CC BY 3.0 IGO)
* company tax: Tax Foundation, Corporate Tax Rates by Country (CC BY-NC 4.0, so only the rate is used)
* which side people drive on, and whether land is sold by the acre: common knowledge, listed below
"""
import csv, html, io, json, math, pathlib, re, statistics, time, urllib.request

import openpyxl

ROOT = pathlib.Path(__file__).resolve().parent.parent
CACHE = ROOT / "target/country-cache"
YEAR = 2025
BANK = "https://api.worldbank.org/v2/country/all/indicator/{i}?format=json&date={a}:{b}&per_page=9000"
FILES = {
    "countries.txt": "https://download.geonames.org/export/dump/countryInfo.txt",
    "incomes.json": "https://api.worldbank.org/pip/v1/pip?country=all&year=MRV&povline=3&fill_gaps=false&format=json",
    "households.xlsx": "https://www.un.org/development/desa/pd/sites/www.un.org.development.desa.pd/files/undesa_pd_2022_hh-size-composition.xlsx",
    "taxes.html": "https://taxfoundation.org/data/all/global/corporate-tax-rates-by-country-2025/",
}
SERIES = {"ppp": "PA.NUS.PPP", "rate": "PA.NUS.FCRF", "made": "NY.GDP.PCAP.CD", "work": "SL.EMP.TOTL.SP.ZS", "young": "SP.POP.0014.TO.ZS"}
# US consumer prices in 2025 next to 2021, the year whose dollars the incomes are in (Bureau of Labor Statistics).
SINCE = 1.19
# An exchange rate older than this many years says little.
OLD = 2
# Places without figures of their own, and one that is about as well off. A guess.
LIKE = {
    "TW": "KR", "KP": "YE", "GI": "IM", "JE": "CHI", "GG": "CHI", "AX": "FI", "VA": "IT", "SJ": "NO", "FK": "GB", "SH": "FJ",
    "RE": "PT", "GP": "PT", "MQ": "PT", "GF": "RO", "YT": "MU", "MF": "PT", "BL": "FR", "PM": "FR", "WF": "FJ", "EH": "MA",
    "VG": "VI", "AI": "AG", "MS": "DM", "BQ": "CW", "CK": "PW", "NU": "PW", "TK": "WS", "NF": "AU", "CX": "AU", "CC": "AU",
}
LEFT = "GB IE AU NZ JP IN PK BD LK NP BT TH MY SG ID BN TL PG HK MO ZA NA BW ZW ZM MZ MW TZ KE UG LS SZ MU SC CY MT GG JE IM JM BB TT GY SR BS BM KY TC VG VI AI AG DM GD LC VC KN MS FJ TO WS KI SB TV NR CK".split()
ACRES = "US GB IE CA IN PK BD LK KE UG TZ GH ZM JM TT BB BS BZ GY AG DM GD LC VC KN MM LR SL MW".split()
SIGNS = {"USD": "$", "EUR": "€", "GBP": "£", "JPY": "¥", "CNY": "¥", "INR": "₹", "KRW": "₩", "NZD": "NZ$", "AUD": "A$", "CAD": "C$", "SGD": "S$", "HKD": "HK$", "MXN": "MX$", "BRL": "R$", "ZAR": "R", "CHF": "CHF ", "PLN": "zł ", "CZK": "Kč ", "KES": "KSh ", "NGN": "₦", "PHP": "₱", "ILS": "₪", "VND": "₫", "TRY": "₺", "UAH": "₴"}


def fetch(name, url):
    CACHE.mkdir(parents=True, exist_ok=True)
    f = CACHE / name
    for wait in (0, 5, 20, 60):
        if f.exists():
            break
        time.sleep(wait)
        try:
            f.write_bytes(urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "life-towers-game/0.1"}), timeout=180).read())
        except OSError as e:
            print("trying again:", name, e, flush=True)
    return f.read_bytes()


def series(key):
    """What is known about each country by year, back to 2011."""
    out = {}
    for r in json.loads(fetch(f"{key}.json", BANK.format(i=SERIES[key], a=2011, b=YEAR)))[1]:
        if r["value"] is not None:
            out.setdefault(r["countryiso3code"], {})[int(r["date"])] = r["value"]
    return out


def newest(years, other=None):
    return years[max(years)] if years else other


def main():
    files = {name: fetch(name, url) for name, url in FILES.items()}
    known = {k: series(k) for k in SERIES}
    medians = {}
    for r in json.loads(files["incomes.json"]):
        if r["median"] and (r["reporting_level"] == "national" or r["country_code"] not in medians):
            medians[r["country_code"]] = r["median"]
    sizes = {}
    for r in openpyxl.load_workbook(io.BytesIO(files["households.xlsx"]), read_only=True)["HH size and composition 2022"].iter_rows(min_row=6, values_only=True):
        try:
            # The newest survey of a country stands last.
            sizes[int(r[1])] = float(r[4])
        except (TypeError, ValueError):
            pass
    cell = lambda c: re.sub(r"\s+", " ", html.unescape(re.sub(r"<[^>]+>", "", c))).strip()
    taxes = {}
    for row in re.findall(r"<tr[^>]*>(.*?)</tr>", files["taxes.html"].decode(errors="replace"), re.S):
        c = [cell(x) for x in re.findall(r"<td[^>]*>(.*?)</td>", row, re.S)]
        if len(c) == 9 and re.fullmatch(r"[A-Z]{3}", c[0]) and re.fullmatch(r"[\d.]+%", c[3]):
            taxes[c[0]] = float(c[3][:-1]) / 100

    # How dear local goods are next to the United States. Official exchange rates can be far from real ones.
    # Bulgaria took the euro in 2026. Its prices are given in euros already, and its exchange rate is not.
    known["rate"]["BGR"] = {y: v / 1.95583 for y, v in known["rate"]["BGR"].items()}
    levels = {}
    for c, ppp in known["ppp"].items():
        both = {y: min(max(v / known["rate"][c][y], 0.15), 1.4) for y, v in ppp.items() if known["rate"].get(c, {}).get(y)}
        if both:
            levels[c] = both
    fit = [(math.log(newest(known["made"][c])), math.log(newest(levels[c]))) for c in levels if max(levels[c]) >= YEAR - 1 and known["made"].get(c)]
    trend = statistics.linear_regression(*zip(*fit))
    usual = lambda made: math.exp(trend.intercept + trend.slope * math.log(made))

    places = [c for c in (line.split("\t") for line in files["countries.txt"].decode().splitlines() if not line.startswith("#")) if len(c) >= 12]
    codes = {c[0]: c[1] for c in places}
    fresh = lambda c: newest({y: v for y, v in known["rate"].get(c, {}).items() if y > YEAR - OLD})
    # What a country has no rate of its own for is often the money of another.
    rates = {c[10]: fresh(c[1]) for c in places if fresh(c[1])} | {"USD": 1, "EUR": fresh("DEU"), "GBP": fresh("GBR"), "DKK": fresh("DNK"), "AUD": fresh("AUS"), "NZD": fresh("NZL")}
    rows = []
    for c in places:
        code, code3, number, name, money = c[0], c[1], int(c[2]), c[4].strip(), "EUR" if c[0] == "BG" else c[10]
        like = codes.get(LIKE.get(code), LIKE.get(code)) or code3
        made = newest(known["made"].get(like, {}))
        if not made:
            continue
        dear = newest(levels.get(like, {})) or usual(made)
        if not 0.4 < dear / usual(made) < 2.5:  # The official exchange rate is not the real one.
            dear = usual(made)
        home = sizes.get(number, 3.5)
        each = medians.get(like)
        income = each * 365 * SINCE * dear if each else 0.35 * made
        young, work = newest(known["young"].get(like, {}), 25.0), newest(known["work"].get(like, {}), 57.0)
        rate = rates.get(money)
        if not rate:
            money, rate = "USD", 1
        rows.append((code, code3, name, SIGNS.get(money, money + " "), round(rate, 5), int(code in LEFT), "acres" if code in ACRES else "hectares", round(home, 2), round(income * home), int(not each or like != code3), round(dear, 3), round(work / 100 * (1 - young / 100), 3), taxes.get(code3, 0.25)))
    out = ROOT / "data/countries.csv"
    with open(out, "w", newline="") as f:
        csv.writer(f, lineterminator="\n").writerows([("code", "code3", "name", "money", "rate", "left", "land", "household", "income", "guess", "level", "working", "tax"), *sorted(rows)])
    print(f"{len(rows)} countries in {out.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
