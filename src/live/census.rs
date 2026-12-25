//! A town in the United States as the government counted it. This is what `tools/make_city.py` does for
//! the cities that come with the game, for any town, and with the newest year of each source.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::names::Town;
use super::shape::{Flat, Near, around, far, simple};
use super::web::{self, ask, json};
use super::{AROUND, Local, MOST, Say, Sheet, Source, Sure, merge, whole};
use crate::city::{Land, Zone};
use crate::config::NS;
use crate::site::map::{Point, area};

const TIGER: &str = "https://tigerweb.geo.census.gov/arcgis/rest/services/TIGERweb/tigerWMS_Current/MapServer";
const ACS: &str = "https://www2.census.gov/programs-surveys/acs/summary_file";
const LODES: &str = "https://lehd.ces.census.gov/data/lodes/LODES8";
const HPMS: &str = "https://geo.dot.gov/server/rest/services/Hosted";
const WAGES: &str = "https://data.bls.gov/cew/data/api";
/// The game's eight trades as industry sectors: shops, tech, finance, cafes, freight, clinics,
/// consulting, property. Law and accounting are counted with consulting.
const TRADES: [&str; NS] = ["CNS07", "CNS09", "CNS10", "CNS18", "CNS08", "CNS16", "CNS12", "CNS11"];
/// Schools, health and public offices.
const SERVICES: [&str; 3] = ["CNS15", "CNS16", "CNS20"];
/// How much of a neighborhood's people and jobs have to be inside a town for it to be part of it.
const MINE: f64 = 0.4;

/// Every thing on a layer of a map service that matches, a page at a time.
fn pages(web: &ureq::Agent, url: &str, form: &[(&str, &str)], step: usize) -> Result<Vec<Value>, String> {
    let url = format!("{url}/query");
    let form = [form, &[("f", "json"), ("outSR", "4326")]].concat();
    let count = ask(web, &url, &[&form[..], &[("returnCountOnly", "true")]].concat())?["count"].as_u64().ok_or("the map service does not count")? as usize;
    let starts: Vec<usize> = (0..count).step_by(step).collect();
    let got = web::several(&starts, 4, |at| ask(web, &url, &[&form[..], &[("resultOffset", at.to_string().as_str()), ("resultRecordCount", step.to_string().as_str())]].concat()));
    let mut out = Vec::with_capacity(count);
    for page in got {
        if let Value::Array(all) = page?["features"].take() {
            out.extend(all);
        }
    }
    Ok(out)
}

fn rings(of: &Value) -> Vec<Vec<[f64; 2]>> {
    serde_json::from_value(of["geometry"]["rings"].clone()).unwrap_or_default()
}

fn text<'a>(of: &'a Value, name: &str) -> &'a str {
    of["attributes"][name].as_str().unwrap_or_default()
}

/// One table of the American Community Survey. It is a text of twenty megabytes sorted by the code of
/// the place, so the lines of one county are found without reading the rest.
struct Table<'a> {
    web: &'a ureq::Agent,
    url: String,
    size: u64,
}

impl Table<'_> {
    fn open<'a>(web: &'a ureq::Agent, year: u32, name: &str) -> Result<Table<'a>, String> {
        let url = format!("{ACS}/{year}/table-based-SF/data/5YRData/acsdt5y{year}-{name}.dat");
        let size = web::size(web, &url)?;
        Ok(Table { web, url, size })
    }

    fn part(&self, from: u64, to: u64) -> Result<String, String> {
        web::get(self.web, &self.url, Some((from, to.min(self.size)))).map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    /// The estimates of every place whose code begins like this, without their margins of error.
    fn rows(&self, start: &str) -> Result<Vec<(String, Vec<f64>)>, String> {
        let (mut low, mut high) = (0, self.size);
        while high - low > 1 << 14 {
            let half = (low + high) / 2;
            let here = self.part(half, half + 400)?;
            // The first whole line after the middle.
            let key = here.split('\n').nth(1).and_then(|l| l.split('|').next()).unwrap_or("~");
            if key < start { low = half } else { high = half }
        }
        let mut long = 1 << 16;
        loop {
            let part = self.part(low, low + long)?;
            let ends = low + long >= self.size;
            let mut lines: Vec<&str> = part.split('\n').skip((low > 0) as usize).collect();
            if !ends {
                lines.pop();
            }
            if ends || lines.last().is_some_and(|l| *l > start && !l.starts_with(start)) {
                let row = |l: &&str| {
                    let mut cell = l.split('|');
                    let code = cell.next()?.to_owned();
                    Some((code, cell.step_by(2).map(|v| v.trim().parse().unwrap_or(0.0)).collect()))
                };
                return Ok(lines.iter().filter(|l| l.starts_with(start)).filter_map(row).collect());
            }
            long *= 4;
        }
    }

    /// The first estimate for one place, if it is known. Unknown figures are far below zero.
    fn first(&self, code: &str) -> Option<f64> {
        self.rows(&format!("{code}|")).ok()?.first()?.1.first().copied().filter(|v| *v > 0.0)
    }
}

/// The newest year for which something works, going back from this one.
fn newest<T>(this: u32, back: u32, work: impl Fn(u32) -> Result<T, String>) -> Result<(u32, T), String> {
    let mut last = String::new();
    for year in (this - back..=this).rev() {
        match work(year) {
            Ok(got) => return Ok((year, got)),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// A table of blocks, of which some columns are added up for each neighborhood. `each` also sees the
/// block and the first column.
fn blocks(gz: &[u8], key: &str, columns: &[&str], mut each: impl FnMut(u64, f64)) -> Result<HashMap<u64, Vec<f64>>, String> {
    let mut lines = web::lines(gz);
    let head = lines.next().ok_or("an empty table of jobs")?;
    let head: Vec<&str> = head.split(',').collect();
    let find = |name: &str| head.iter().position(|h| *h == name).ok_or_else(|| format!("no {name} in the table of jobs"));
    let at = find(key)?;
    let wanted: Vec<usize> = columns.iter().map(|c| find(c)).collect::<Result<_, _>>()?;
    let mut out: HashMap<u64, Vec<f64>> = HashMap::new();
    for line in lines {
        let cell: Vec<&str> = line.split(',').collect();
        let Some(block) = cell.get(at).and_then(|c| c.parse::<u64>().ok()) else { continue };
        let value = |k: usize| cell.get(k).and_then(|c| c.parse::<f64>().ok()).unwrap_or(0.0);
        // A block has fifteen digits, and its neighborhood the first twelve of them.
        let sums = out.entry(block / 1000).or_insert_with(|| vec![0.0; wanted.len()]);
        sums.iter_mut().zip(&wanted).for_each(|(s, &k)| *s += value(k));
        each(block, value(wanted[0]));
    }
    Ok(out)
}

/// The town's code and its outline: a city, a place that is only counted as one, or a township.
fn limits(web: &ureq::Agent, layer: impl Fn(&str) -> Option<u64>, t: &Town) -> Result<(String, Vec<Vec<[f64; 2]>>), String> {
    let at = format!("{},{}", t.at[1], t.at[0]);
    let mut found: Vec<(bool, String, Vec<Vec<[f64; 2]>>)> = Vec::new();
    for name in ["Incorporated Places", "Census Designated Places", "County Subdivisions"] {
        let Some(id) = layer(name) else { continue };
        let form = [("where", "1=1"), ("geometry", &at), ("geometryType", "esriGeometryPoint"), ("inSR", "4326"), ("spatialRel", "esriSpatialRelIntersects"), ("outFields", "GEOID,BASENAME"), ("geometryPrecision", "6")];
        for f in pages(web, &format!("{TIGER}/{id}"), &form, 100)? {
            let same = [&t.name, &t.plain].iter().any(|n| n.eq_ignore_ascii_case(text(&f, "BASENAME")));
            found.push((same, text(&f, "GEOID").to_owned(), rings(&f)));
        }
    }
    let best = found.iter().position(|f| f.0).unwrap_or(0);
    if found.is_empty() { Err("the Census Bureau knows no town there".into()) } else { let f = found.swap_remove(best); Ok((f.1, f.2)) }
}

pub(super) fn town(web: &ureq::Agent, t: &Town, this: u32, say: Say) -> Result<(Sheet, Local, Vec<Source>), String> {
    say("Asking the Census Bureau where the town ends");
    let layers = json(web, &format!("{TIGER}?f=json"))?;
    let layer = |name: &str| layers["layers"].as_array()?.iter().find(|l| l["name"] == name)?["id"].as_u64();
    let (code, border) = limits(web, layer, t)?;
    let state = code[..2].to_owned();
    let post = t.region[0].to_lowercase();
    let flat = Flat { middle: t.at };
    let [low, high] = around(&border.iter().flat_map(|r| flat.ring(r)).collect::<Vec<_>>());
    let area_of = flat.bounds(low.map(|v| v - AROUND), high.map(|v| v + AROUND));
    let area_of = area_of.map(|v| format!("{v:.5}")).join(",");
    let within = [("geometry", area_of.as_str()), ("geometryType", "esriGeometryEnvelope"), ("inSR", "4326"), ("spatialRel", "esriSpatialRelIntersects")];

    say("Reading its neighborhoods, people, homes, jobs and traffic");
    let known = |name: &str| layer(name).ok_or("the Census Bureau's map has changed");
    let areas = || {
        let here = format!("STATE='{state}'");
        pages(web, &format!("{TIGER}/{}", known("Census Block Groups")?), &[&within[..], &[("where", &here), ("outFields", "GEOID,CENTLAT,CENTLON,AREALAND"), ("maxAllowableOffset", "0.0012"), ("geometryPrecision", "5")]].concat(), 200)
    };
    let jobs = |kind: &str, year: u32| web::get(web, &format!("{LODES}/{post}/{kind}/{post}_{kind}_S000_JT00_{year}.csv.gz"), None);
    let traffic = || roads(web, &post.to_uppercase(), &within, flat);
    let (areas, work, live, cross, traffic) = std::thread::scope(|s| {
        let areas = s.spawn(areas);
        let work = s.spawn(|| newest(this, 5, |y| jobs("wac", y)).and_then(|(y, now)| Ok((y, now, jobs("wac", y - 10)?))));
        let live = s.spawn(|| newest(this, 5, |y| jobs("rac", y)));
        let cross = s.spawn(|| web::get(web, &format!("{LODES}/{post}/{post}_xwalk.csv.gz"), None));
        let traffic = s.spawn(traffic);
        let gone = || "the download broke off".to_owned();
        (areas.join().unwrap_or_else(|_| Err(gone())), work.join().unwrap_or_else(|_| Err(gone())), live.join().unwrap_or_else(|_| Err(gone())), cross.join().unwrap_or_else(|_| Err(gone())), traffic.join().unwrap_or_else(|_| Err(gone())))
    });
    let (areas, (jobs_year, now, before), (_, live), cross) = (areas?, work?, live?, cross?);
    // Where nobody counts cars, every road is an ordinary one.
    let (roads_year, roads) = traffic.unwrap_or_default();

    say("Working out which neighborhoods belong to it");
    // A growing town covers parts of many neighborhoods, and none of them is all of it.
    let column = if code.len() == 7 { "stplc" } else { "ctycsub" };
    let mut lines = web::lines(&cross);
    let head = lines.next().unwrap_or_default();
    let place = head.split(',').position(|h| h == column).ok_or("the list of blocks has changed")?;
    let mine: HashSet<u64> = lines.filter(|l| cells(l).nth(place).is_some_and(|c| c == code)).filter_map(|l| l.split(',').next()?.parse().ok()).collect();
    let mut share: HashMap<u64, [f64; 2]> = HashMap::new();
    let mut count = |block: u64, n: f64| {
        let s = share.entry(block / 1000).or_default();
        s[1] += n;
        s[0] += if mine.contains(&block) { n } else { 0.0 };
    };
    let wanted = [&["C000"], &TRADES[..], &SERVICES[..]].concat();
    let work = blocks(&now, "w_geocode", &wanted, &mut count)?;
    let live = blocks(&live, "h_geocode", &["C000"], &mut count)?;
    let ours: HashSet<u64> = share.iter().filter(|(_, s)| s[0] > 0.0 && s[0] >= MINE * s[1]).map(|s| *s.0).collect();

    let counties: HashSet<String> = areas.iter().map(|f| text(f, "GEOID")[..5].to_owned()).collect();
    let mut counties: Vec<String> = counties.into_iter().collect();
    counties.sort();
    let (year, homes) = newest(this, 4, |y| Table::open(web, y, "b25002"))?;
    let people = Table::open(web, year, "b01003")?;
    let income = Table::open(web, year, "b19013")?;
    let tables = [&homes, &people, &income];
    let asked: Vec<(usize, &String)> = (0..3).flat_map(|k| counties.iter().map(move |c| (k, c))).collect();
    let got = web::several(&asked, 6, |(k, c)| tables[*k].rows(&format!("1500000US{c}")));
    let mut figures: [HashMap<u64, Vec<f64>>; 3] = Default::default();
    for ((k, _), rows) in asked.iter().zip(got) {
        figures[*k].extend(rows?.into_iter().filter_map(|(code, v)| Some((code.split("US").nth(1)?.parse().ok()?, v))));
    }

    let county = areas.iter().map(|f| text(f, "GEOID")).find(|c| c.parse().is_ok_and(|c: u64| ours.contains(&c))).ok_or("no neighborhood belongs to the town")?[..5].to_owned();
    let place = format!("{}US{code}", if code.len() == 7 { "1600000" } else { "0600000" });
    let nation = "0100000US".to_owned();
    let (here, wide) = (place.as_str(), format!("0500000US{county}"));
    let typical = |table: &Table| table.first(here).or_else(|| table.first(&wide));
    let usual = typical(&income).ok_or("nobody knows what people earn there")?;

    let spot = |f: &Value| Some([text(f, "CENTLON").parse().ok()?, text(f, "CENTLAT").parse().ok()?]);
    let codes = |f: &Value| text(f, "GEOID").parse::<u64>().ok();
    let base: Vec<[f64; 2]> = areas.iter().filter(|f| codes(f).is_some_and(|c| ours.contains(&c))).filter_map(spot).collect();
    let mean = |k: usize| base.iter().map(|p| p[k]).sum::<f64>() / base.len() as f64;
    let middle = [mean(1), mean(0)].map(|v| (v * 1e5).round() / 1e5);
    let flat = Flat { middle };
    let base: Vec<[f64; 2]> = base.into_iter().map(|p| flat.local(p)).collect();
    let near = Near::new(&base);
    let stretches: Vec<[f64; 2]> = roads.iter().map(|r| flat.local(r.0)).collect();
    let lanes = Near::new(if stretches.is_empty() { &[[0.0; 2]] } else { &stretches });

    let mut zones: Vec<Zone> = Vec::new();
    for f in &areas {
        let (Some(id), Some(at)) = (codes(f), spot(f)) else { continue };
        let at = flat.local(at);
        let inside = ours.contains(&id);
        if !inside && far(base[near.nearest(at)], at) > AROUND {
            continue;
        }
        let figure = |k: usize, i: usize| figures[k].get(&id).and_then(|v| v.get(i)).copied().unwrap_or(0.0).max(0.0);
        let w = |i: usize| work.get(&id).map_or(0.0, |w| w[i]);
        // The busiest of the nearest stretches of road is the one people wait on.
        let mut close: Vec<usize> = if stretches.is_empty() { Vec::new() } else { [1.0, 3.0, 12.0].iter().map(|&km| lanes.within(at, km).collect::<Vec<_>>()).find(|l| l.len() >= 12).unwrap_or_default() };
        close.sort_by(|&a, &b| far(stretches[a], at).total_cmp(&far(stretches[b], at)));
        let road = close.iter().take(12).map(|&k| (roads[k].1, roads[k].2)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((6000.0, 2.0));
        let earn = figure(2, 0);
        let outline = if inside { rings(f).iter().map(|r| flat.ring(r)).max_by(|a, b| area(a).abs().total_cmp(&area(b).abs())).unwrap_or_default() } else { Vec::new() };
        zones.push(Zone {
            id: text(f, "GEOID").to_owned(),
            at: at.map(|v| (v * 1000.0).round() / 1000.0),
            inside,
            km2: (text(f, "AREALAND").parse().unwrap_or_else(|_| f["attributes"]["AREALAND"].as_f64().unwrap_or(0.0)) / 1e3).round() / 1e3,
            people: figure(1, 0),
            homes: figure(0, 0),
            lived_in: figure(0, 1),
            income: if earn > 0.0 { earn } else { usual },
            workers: live.get(&id).map_or(0.0, |v| v[0]),
            jobs: std::array::from_fn(|i| w(1 + i)),
            all_jobs: w(0),
            services: (0..SERVICES.len()).map(|i| w(1 + NS + i)).sum(),
            cars: road.0,
            lanes: road.1.max(1.0),
            outline,
        });
    }
    zones.sort_by(|a, b| a.id.cmp(&b.id));
    // As fine as the game's map can show, and finer for the small patches a growing town takes in.
    let wide_map = { let [a, b] = around(&border.iter().flat_map(|r| flat.ring(r)).collect::<Vec<_>>()); (b[0] - a[0]).max(b[1] - a[1]) as f32 };
    let limits: Vec<Vec<Point>> = border.iter().map(|r| flat.ring(r)).filter(|r| r.len() > 2 && area(r) < 0.0).map(|r| simple(&r, (wide_map / 800.0).min(0.05 * area(&r).abs().sqrt()))).collect();
    if zones.iter().filter(|z| z.inside).count() > MOST {
        zones = merge(zones, &limits);
    }

    say("Looking up what homes are worth and what builders earn");
    let growth = |now: f64, then: f64, years: f64| if now > 0.0 && then > 0.0 { ((now / then).powf(1.0 / years) - 1.0).clamp(-0.02, 0.06) } else { 0.0 };
    let total = |of: &HashMap<u64, Vec<f64>>| of.iter().filter(|(k, _)| format!("{k:012}").starts_with(&county)).map(|(_, v)| v[0]).sum::<f64>();
    let before = blocks(&before, "w_geocode", &["C000"], |_, _| ())?;
    let then = Table::open(web, year - 3, "b25002").ok().and_then(|t| t.first(&wide)).unwrap_or(0.0);
    let worth = Table::open(web, year, "b25077")?;
    let value = typical(&worth).ok_or("nobody knows what homes are worth there")?;
    let tax = Table::open(web, year, "b25103").ok().and_then(|t| typical(&t)).map_or(0.011, |paid| paid / value);
    let value_here = value / worth.first(&nation).unwrap_or(value);
    let wage = |area: &str| -> Option<f64> {
        let (_, text) = newest(this, 1, |y| (1..=4).rev().find_map(|q| web::get(web, &format!("{WAGES}/{y}/{q}/area/{area}.csv"), None).ok()).ok_or_else(|| "no wages".to_owned())).ok()?;
        builders(&String::from_utf8_lossy(&text))
    };
    let pay = wage(&county).zip(wage("US000")).map(|(here, all)| here / all);

    let sheet = Sheet {
        name: t.full(),
        code,
        currency: "$".into(),
        land: Land::Acres,
        drive_left: false,
        credit: if roads.is_empty() { "U.S. Census Bureau".into() } else { "U.S. Census Bureau, Federal Highway Administration".into() },
        middle,
        jobs_growth: growth(total(&work), total(&before), 10.0),
        homes_growth: growth(homes.first(&wide).unwrap_or(0.0), then, 3.0),
        limits,
        zones,
    };
    let survey = format!("U.S. Census Bureau, American Community Survey {} to {year}", year - 4);
    let mut from = vec![
        Source::new("People, homes and incomes", &survey, Sure::Counted),
        Source::new("Jobs", &format!("U.S. Census Bureau, LEHD {jobs_year}"), Sure::Counted),
        if roads.is_empty() { Source::new("Traffic", "Nobody counts it here, so every road is an ordinary one", Sure::Guess) } else { Source::new("Traffic", &format!("Federal Highway Administration, {roads_year}"), Sure::Counted) },
        Source::new("What homes are worth, and property tax", &survey, Sure::Counted),
    ];
    if pay.is_some() {
        from.push(Source::new("What builders earn", "U.S. Bureau of Labor Statistics", Sure::Counted));
    }
    let people = whole(&sheet.zones, |z| z.people);
    Ok((sheet, Local { home: value, above: value_here, tax, wages: pay.unwrap_or(1.0), people, abroad: None }, from))
}

/// The cells of a line in which some texts stand in quotes, with commas of their own.
pub(super) fn cells(line: &str) -> impl Iterator<Item = &str> {
    let mut quoted = false;
    line.split(move |c: char| {
        quoted ^= c == '"';
        c == ',' && !quoted
    })
    .map(|c| c.trim_matches('"'))
}

/// What builders in private firms are paid a week, from a county's table of wages.
fn builders(table: &str) -> Option<f64> {
    let mut lines = table.lines();
    let head: Vec<&str> = cells(lines.next()?).collect();
    let find = |name: &str| head.iter().position(|h| *h == name);
    let (owner, trade, pay) = (find("own_code")?, find("industry_code")?, find("avg_wkly_wage")?);
    lines.map(|l| cells(l).collect::<Vec<_>>()).find(|c| c.get(owner) == Some(&"5") && c.get(trade) == Some(&"23"))?.get(pay)?.parse().ok().filter(|p| *p > 0.0)
}

type Stretch = ([f64; 2], f64, f64);

/// Cars a day and lanes of the main roads, but for the interstates, in the newest year there is.
fn roads(web: &ureq::Agent, state: &str, within: &[(&str, &str)], _: Flat) -> Result<(u32, Vec<Stretch>), String> {
    let list = json(web, &format!("{HPMS}?f=json"))?;
    let start = format!("Hosted/HPMS_FULL_{state}_");
    let mut years: Vec<u32> = list["services"].as_array().ok_or("the list of roads has changed")?.iter().filter_map(|s| s["name"].as_str()?.strip_prefix(&start)?.parse().ok()).collect();
    years.sort_by(|a, b| b.cmp(a));
    let mut last = "nobody counts cars there".to_owned();
    for year in years.into_iter().take(3) {
        let form = [within, &[("where", "aadt>0 AND f_system>=2 AND f_system<=5"), ("outFields", "aadt,through_lanes"), ("maxAllowableOffset", "0.001"), ("geometryPrecision", "5")]].concat();
        match pages(web, &format!("{HPMS}/HPMS_FULL_{state}_{year}/FeatureServer/0"), &form, 2000) {
            Ok(all) if !all.is_empty() => {
                let mut out = Vec::new();
                for f in &all {
                    let number = |name: &str| f["attributes"][name].as_f64();
                    let paths: Vec<Vec<[f64; 2]>> = serde_json::from_value(f["geometry"]["paths"].clone()).unwrap_or_default();
                    for p in paths.iter().filter(|p| !p.is_empty()) {
                        out.push((p[p.len() / 2], number("aadt").unwrap_or(0.0), number("through_lanes").filter(|l| *l > 0.0).unwrap_or(2.0)));
                    }
                }
                return Ok((year, out));
            }
            Ok(_) => {}
            Err(e) => last = e,
        }
    }
    Err(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_are_added_up_by_neighborhood() {
        use std::io::Write;
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(b"w_geocode,C000,CA01,CNS07\n160010001001000,5,1,2\n160010001001001,7,1,3\n160010001002000,1,0,1\n").unwrap();
        let mut seen = 0.0;
        let all = blocks(&gz.finish().unwrap(), "w_geocode", &["C000", "CNS07"], |_, n| seen += n).unwrap();
        assert_eq!((all[&160_010_001_001].clone(), all[&160_010_001_002].clone(), seen), (vec![12.0, 5.0], vec![1.0, 1.0], 13.0));
    }

    #[test]
    fn a_comma_inside_quotes_does_not_begin_a_new_cell() {
        assert_eq!(cells("1,\"Boise City, ID\",7").collect::<Vec<_>>(), ["1", "Boise City, ID", "7"]);
        let table = "\"area_fips\",\"own_code\",\"industry_code\",\"avg_wkly_wage\"\n\"16001\",\"0\",\"23\",\"1\"\n\"16001\",\"5\",\"23\",\"1793\"\n";
        assert_eq!(builders(table), Some(1793.0));
        assert_eq!(builders(""), None);
    }
}
