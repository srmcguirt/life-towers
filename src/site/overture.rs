//! Reads the newest map of a small part of the world from Overture Maps, straight from the public
//! files, which hold the whole world. A file is a table whose rows are sorted by place, so only the
//! few megabytes around a lot are ever downloaded.
//!
//! No key is needed, and nothing is sent but which parts of which files are wanted.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::{Buf, Bytes};
use parquet::column::reader::{ColumnReader, ColumnReaderImpl};
use parquet::data_type::{ByteArray, DataType};
use parquet::errors::ParquetError;
use parquet::file::metadata::RowGroupMetaData;
use parquet::file::reader::{ChunkReader, FileReader, Length, RowGroupReader, SerializedFileReader};
use parquet::file::statistics::Statistics;

const CATALOG: &str = "https://stac.overturemaps.org";
/// Bytes at the end of a file that usually hold its table of contents.
const TAIL: u64 = 1 << 20;

/// West, south, east and north, in degrees.
pub type Bounds = [f64; 4];

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Point([f64; 2]),
    Line(Vec<[f64; 2]>),
    /// Outlines of an area. A point is inside when it is inside an odd number of them.
    Area(Vec<Vec<[f64; 2]>>),
}

/// One thing on the map, with what is known about it. Longitude comes first in its points.
#[derive(Clone, Debug)]
pub struct Feature {
    pub shape: Shape,
    pub group: String,
    pub class: String,
    pub name: Option<String>,
    pub height: Option<f64>,
    pub floors: Option<f64>,
    /// How sure the makers of the map are that a business is there.
    pub sure: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct Raw {
    /// Date of the map, such as "2026-12-16.0".
    pub release: String,
    pub buildings: Vec<Feature>,
    pub roads: Vec<Feature>,
    pub water: Vec<Feature>,
    /// What people use the land for, and what grows on it as seen from space.
    pub uses: Vec<Feature>,
    pub cover: Vec<Feature>,
    pub land: Vec<Feature>,
    pub places: Vec<Feature>,
}

pub(super) fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    ureq::Agent::config_builder().tls_config(tls).user_agent("life-towers-game/0.1").timeout_connect(Some(Duration::from_secs(10))).timeout_global(Some(Duration::from_secs(60))).build().into()
}

pub(super) fn get(web: &ureq::Agent, url: &str, part: Option<(u64, u64)>) -> Result<Bytes, String> {
    let mut last = String::new();
    for wait in [0, 1, 3] {
        std::thread::sleep(Duration::from_secs(wait));
        let mut ask = web.get(url);
        if let Some((from, to)) = part {
            ask = ask.header("Range", format!("bytes={from}-{}", to - 1));
        }
        match ask.call() {
            // Without this a server that ignores the question would send a gigabyte.
            Ok(r) if part.is_some() && r.status() != 206 => return Err(format!("{url}: cannot be read in parts")),
            Ok(mut r) => match r.body_mut().with_config().limit(200 << 20).read_to_vec() {
                Ok(all) => return Ok(all.into()),
                Err(e) => last = e.to_string(),
            },
            Err(ureq::Error::StatusCode(code)) if code < 500 => return Err(format!("{url}: {code}")),
            Err(e) => last = e.to_string(),
        }
    }
    Err(format!("{url}: {last}"))
}

fn json(web: &ureq::Agent, url: &str) -> Result<serde_json::Value, String> {
    serde_json::from_slice(&get(web, url, None)?).map_err(|e| format!("{url}: {e}"))
}

/// A file on the web, of which some parts are here.
#[derive(Clone)]
struct Remote {
    web: ureq::Agent,
    url: Arc<str>,
    size: u64,
    here: Arc<Mutex<Vec<(u64, Bytes)>>>,
}

impl Remote {
    fn open(web: &ureq::Agent, url: &str, size: u64) -> Result<Remote, String> {
        let r = Remote { web: web.clone(), url: url.into(), size, here: Default::default() };
        r.bring(size.saturating_sub(TAIL), size)?;
        Ok(r)
    }

    fn bring(&self, from: u64, to: u64) -> Result<(), String> {
        let part = get(&self.web, &self.url, Some((from, to)))?;
        self.here.lock().unwrap().push((from, part));
        Ok(())
    }

    /// Everything that is here from a place on, for at least so many bytes.
    fn from(&self, start: u64, least: usize) -> parquet::errors::Result<Bytes> {
        let found = |r: &Remote| r.here.lock().unwrap().iter().find(|(at, b)| *at <= start && start + least as u64 <= at + b.len() as u64).map(|(at, b)| b.slice((start - at) as usize..));
        if let Some(b) = found(self) {
            return Ok(b);
        }
        self.bring(start, (start + (least as u64).max(1 << 16)).min(self.size)).map_err(ParquetError::General)?;
        found(self).ok_or_else(|| ParquetError::General(format!("{}: the download was cut short", self.url)))
    }
}

impl Length for Remote {
    fn len(&self) -> u64 {
        self.size
    }
}

impl ChunkReader for Remote {
    type T = bytes::buf::Reader<Bytes>;

    fn get_read(&self, start: u64) -> parquet::errors::Result<Self::T> {
        Ok(self.from(start, 1)?.reader())
    }

    fn get_bytes(&self, start: u64, length: usize) -> parquet::errors::Result<Bytes> {
        Ok(self.from(start, length)?.slice(..length))
    }
}

/// A whole column, with a gap where a row has nothing.
fn column<T: DataType>(mut c: ColumnReaderImpl<T>, rows: usize, deepest: i16) -> parquet::errors::Result<Vec<Option<T::T>>> {
    let (mut values, mut levels) = (Vec::with_capacity(rows), Vec::with_capacity(rows));
    while c.read_records(rows, Some(&mut levels), None, &mut values)?.0 > 0 {}
    let mut values = values.into_iter();
    // A column that is never empty has no levels.
    Ok(if deepest == 0 { values.map(Some).collect() } else { levels.into_iter().map(|l| if l == deepest { values.next() } else { None }).collect() })
}

enum Column {
    Numbers(Vec<Option<f64>>),
    Texts(Vec<Option<ByteArray>>),
}

impl Column {
    fn number(&self, row: usize) -> Option<f64> {
        if let Column::Numbers(n) = self { *n.get(row)? } else { None }
    }

    fn bytes(&self, row: usize) -> Option<&[u8]> {
        if let Column::Texts(t) = self { t.get(row)?.as_ref().map(|b| b.data()) } else { None }
    }

    fn text(&self, row: usize) -> Option<String> {
        self.bytes(row).map(|b| String::from_utf8_lossy(b).into_owned())
    }
}

fn position(group: &RowGroupMetaData, name: &str) -> Option<usize> {
    group.columns().iter().position(|c| c.column_path().string() == name)
}

fn read(file: &Remote, rows: &dyn RowGroupReader, name: &str) -> Result<Option<Column>, String> {
    let Some(i) = position(rows.metadata(), name) else { return Ok(None) };
    let part = rows.metadata().column(i);
    let (start, long) = part.byte_range();
    // All of it at once: the reader would otherwise ask for every page by itself.
    file.from(start, long as usize).map_err(|e| e.to_string())?;
    let (n, deepest) = (rows.metadata().num_rows() as usize, part.column_descr().max_def_level());
    let wide = |v: Vec<Option<f32>>| v.into_iter().map(|x| x.map(f64::from)).collect();
    let got = match rows.get_column_reader(i).map_err(|e| e.to_string())? {
        ColumnReader::FloatColumnReader(c) => column(c, n, deepest).map(|v| Column::Numbers(wide(v))),
        ColumnReader::DoubleColumnReader(c) => column(c, n, deepest).map(Column::Numbers),
        ColumnReader::Int32ColumnReader(c) => column(c, n, deepest).map(|v| Column::Numbers(v.into_iter().map(|x| x.map(f64::from)).collect())),
        ColumnReader::ByteArrayColumnReader(c) => column(c, n, deepest).map(Column::Texts),
        _ => return Err(format!("{name}: not a number or a text")),
    };
    got.map(Some).map_err(|e| format!("{name}: {e}"))
}

/// Could a group of rows hold anything within the bounds?
fn near(group: &RowGroupMetaData, b: Bounds) -> bool {
    let limits = |name: &str| {
        let found = position(group, name).and_then(|i| group.column(i).statistics());
        match found {
            Some(Statistics::Float(s)) => (s.min_opt().map(|v| *v as f64), s.max_opt().map(|v| *v as f64)),
            Some(Statistics::Double(s)) => (s.min_opt().copied(), s.max_opt().copied()),
            _ => (None, None),
        }
    };
    let under = |name: &str, most: f64| limits(name).0.is_none_or(|v| v <= most);
    let over = |name: &str, least: f64| limits(name).1.is_none_or(|v| v >= least);
    under("bbox.xmin", b[2]) && over("bbox.xmax", b[0]) && under("bbox.ymin", b[3]) && over("bbox.ymax", b[1])
}

/// Everything of one kind that touches the bounds.
fn layer(web: &ureq::Agent, release: &str, kind: &str, b: Bounds) -> Result<Vec<Feature>, String> {
    let home = format!("{CATALOG}/{release}/{kind}");
    let list = json(web, &format!("{home}/collection.json"))?;
    let boxes = list["extent"]["spatial"]["bbox"].as_array().ok_or("the catalog has changed")?;
    let mut out = Vec::new();
    // The first box is the whole world, and the others are the files in order.
    for (k, area) in boxes.iter().skip(1).enumerate() {
        let side = |i: usize| area[i].as_f64().unwrap_or(f64::NAN);
        if side(0) > b[2] || side(2) < b[0] || side(1) > b[3] || side(3) < b[1] {
            continue;
        }
        let item = json(web, &format!("{home}/{k:05}/{k:05}.json"))?;
        let aws = &item["assets"]["aws"];
        let url = aws["href"].as_str().ok_or("the catalog has changed")?;
        let size = match aws["file:size"].as_u64() {
            Some(n) => n,
            None => web.head(url).call().map_err(|e| e.to_string())?.headers().get("content-length").and_then(|v| v.to_str().ok()?.parse().ok()).ok_or("a file without a size")?,
        };
        let file = Remote::open(web, url, size)?;
        let table = SerializedFileReader::new(file.clone()).map_err(|e| e.to_string())?;
        for g in 0..table.num_row_groups() {
            if near(table.metadata().row_group(g), b) {
                rows(&file, &*table.get_row_group(g).map_err(|e| e.to_string())?, b, &mut out)?;
            }
        }
    }
    Ok(out)
}

fn rows(file: &Remote, group: &dyn RowGroupReader, b: Bounds, out: &mut Vec<Feature>) -> Result<(), String> {
    let get = |name: &str| read(file, group, name);
    let side = |name: &str| get(name)?.ok_or_else(|| format!("no {name} in the map"));
    let (x0, y0, x1, y1) = (side("bbox.xmin")?, side("bbox.ymin")?, side("bbox.xmax")?, side("bbox.ymax")?);
    let hit = |k: &usize| {
        let far = |c: &Column| c.number(*k);
        matches!((far(&x0), far(&y0), far(&x1), far(&y1)), (Some(w), Some(s), Some(e), Some(n)) if w <= b[2] && s <= b[3] && e >= b[0] && n >= b[1])
    };
    let wanted: Vec<usize> = (0..group.metadata().num_rows() as usize).filter(hit).collect();
    if wanted.is_empty() {
        return Ok(());
    }
    let shapes = side("geometry")?;
    let [group_of, class, trade, name, height, floors, sure, below] = ["subtype", "class", "taxonomy.primary", "names.primary", "height", "num_floors", "confidence", "level"].map(get);
    let (group_of, class, trade, name, height, floors, sure, below) = (group_of?, class?, trade?, name?, height?, floors?, sure?, below?);
    for k in wanted {
        // Tunnels and basements are out of sight.
        if below.as_ref().and_then(|c| c.number(k)).is_some_and(|v| v < 0.0) {
            continue;
        }
        let text = |c: &Option<Column>| c.as_ref().and_then(|c| c.text(k));
        let number = |c: &Option<Column>| c.as_ref().and_then(|c| c.number(k));
        for shape in shapes.bytes(k).and_then(|b| shape(&mut { b })).unwrap_or_default() {
            out.push(Feature { shape, group: text(&group_of).unwrap_or_default(), class: text(&class).or_else(|| text(&trade)).unwrap_or_default(), name: text(&name), height: number(&height), floors: number(&floors), sure: number(&sure) });
        }
    }
    Ok(())
}

/// Reads "well-known binary", the usual way to store shapes. None if it is cut short or unusual.
fn shape(b: &mut &[u8]) -> Option<Vec<Shape>> {
    let little = b.try_get_u8().ok()? == 1;
    let count = |b: &mut &[u8]| if little { b.try_get_u32_le() } else { b.try_get_u32() }.ok();
    let point = |b: &mut &[u8]| {
        let one = |b: &mut &[u8]| if little { b.try_get_f64_le() } else { b.try_get_f64() }.ok();
        Some([one(b)?, one(b)?])
    };
    let line = |b: &mut &[u8]| (0..count(b)?).map(|_| point(b)).collect::<Option<Vec<_>>>();
    Some(match count(b)? {
        1 => vec![Shape::Point(point(b)?)],
        2 => vec![Shape::Line(line(b)?)],
        3 => vec![Shape::Area((0..count(b)?).map(|_| line(b)).collect::<Option<_>>()?)],
        4..=7 => {
            let mut all = Vec::new();
            for _ in 0..count(b)? {
                all.extend(shape(b)?);
            }
            all
        }
        _ => return None,
    })
}

/// The newest map of everything within the bounds.
pub fn download(b: Bounds) -> Result<Raw, String> {
    let web = agent();
    let release = json(&web, &format!("{CATALOG}/catalog.json"))?["latest"].as_str().ok_or("the catalog has changed")?.to_owned();
    // It becomes part of an address, so it had better be a date.
    if !release.chars().all(|c| c.is_ascii_digit() || matches!(c, '-' | '.')) {
        return Err("the catalog has changed".into());
    }
    let kinds = ["buildings/building", "transportation/segment", "base/water", "base/land_use", "base/land_cover", "base/land", "places/place"];
    let (web, date) = (&web, release.as_str());
    let all: Vec<Result<Vec<Feature>, String>> = std::thread::scope(|s| {
        let work: Vec<_> = kinds.iter().map(|kind| s.spawn(move || layer(web, date, kind, b))).collect();
        work.into_iter().map(|w| w.join().unwrap_or_else(|_| Err("the map could not be read".into()))).collect()
    });
    let mut all = all.into_iter();
    let mut next = || all.next().expect("one for each kind");
    Ok(Raw { buildings: next()?, roads: next()?, water: next()?, uses: next()?, cover: next()?, land: next()?, places: next()?, release })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_are_read_and_nonsense_is_not() {
        let mut square = vec![1u8, 3, 0, 0, 0, 1, 0, 0, 0, 4, 0, 0, 0];
        for v in [0.0f64, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 0.0] {
            square.extend(v.to_le_bytes());
        }
        assert_eq!(shape(&mut &square[..]), Some(vec![Shape::Area(vec![vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 0.0]]])]));
        let mut two = vec![1u8, 6, 0, 0, 0, 2, 0, 0, 0];
        two.extend(&square);
        two.extend(&square);
        assert_eq!(shape(&mut &two[..]).unwrap().len(), 2);
        assert_eq!(shape(&mut &square[..40]), None);
        assert_eq!(shape(&mut &[][..]), None);
    }
}
