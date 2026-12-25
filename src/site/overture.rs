//! Reads the newest map of a small part of the world from Overture Maps, straight from the public
//! files, which hold the whole world. A file is a table whose rows are sorted by place, so only the
//! few megabytes around a lot are ever downloaded.
//!
//! No key is needed, and nothing is sent but which parts of which files are wanted.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use bytes::{Buf, Bytes};
use parquet::column::reader::{ColumnReader, ColumnReaderImpl};
use parquet::data_type::{ByteArray, DataType};
use parquet::errors::ParquetError;
use parquet::file::metadata::RowGroupMetaData;
use parquet::file::reader::{ChunkReader, FileReader, Length, RowGroupReader, SerializedFileReader};
use parquet::file::statistics::Statistics;

use crate::live::names::readable;
use crate::live::web::{self, get, json};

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
    /// In letters that the game can show. Where people write in others, it is the English name if there is one.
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

    /// The same file with nothing but its end, as it was when it was opened.
    fn again(&self) -> Remote {
        let end = self.here.lock().unwrap()[0].clone();
        Remote { here: Arc::new(Mutex::new(vec![end])), ..self.clone() }
    }

    fn bring(&self, from: u64, to: u64) -> Result<(), String> {
        let part = get(&self.web, &self.url, Some((from, to)))?;
        self.here.lock().unwrap().push((from, part));
        Ok(())
    }

    /// Everything that is here from a place on, for at least so many bytes.
    fn from(&self, start: u64, least: usize) -> parquet::errors::Result<Bytes> {
        // The part that goes on the longest: a reader takes more than it asks for, and parts overlap.
        let end = |(at, b): &(u64, Bytes)| at + b.len() as u64;
        let found = |r: &Remote| r.here.lock().unwrap().iter().filter(|p| p.0 <= start && start + least as u64 <= end(p)).max_by_key(|p| end(p)).map(|(at, b)| b.slice((start - at) as usize..));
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

/// Every text of a column that holds a list in each row, and the row it is in, with a gap where one is missing.
fn lists(file: &Remote, rows: &dyn RowGroupReader, name: &str) -> Result<Vec<(usize, Option<ByteArray>)>, String> {
    let Some(i) = position(rows.metadata(), name) else { return Ok(Vec::new()) };
    let part = rows.metadata().column(i);
    let (start, long) = part.byte_range();
    file.from(start, long as usize).map_err(|e| e.to_string())?;
    let ColumnReader::ByteArrayColumnReader(mut c) = rows.get_column_reader(i).map_err(|e| e.to_string())? else { return Err(format!("{name}: not a text")) };
    let (mut values, mut deep, mut again) = (Vec::new(), Vec::new(), Vec::new());
    while c.read_records(rows.metadata().num_rows() as usize, Some(&mut deep), Some(&mut again), &mut values).map_err(|e| format!("{name}: {e}"))?.0 > 0 {}
    let (deepest, mut values, mut row) = (part.column_descr().max_def_level(), values.into_iter(), 0);
    Ok(deep.into_iter().zip(again).enumerate().map(|(k, (deep, again))| {
        // A zero says that the next row begins.
        row += (again == 0 && k > 0) as usize;
        (row, if deep == deepest { values.next() } else { None })
    }).collect())
}

/// What things are called in English, by row.
fn english(file: &Remote, rows: &dyn RowGroupReader) -> Result<HashMap<usize, String>, String> {
    let [languages, names] = ["key", "value"].map(|part| lists(file, rows, &format!("names.common.key_value.{part}")));
    Ok(languages?.into_iter().zip(names?).filter_map(|((row, language), (_, name))| {
        let name = String::from_utf8_lossy(name?.data()).into_owned();
        (language?.data() == b"en" && readable(&name)).then_some((row, name))
    }).collect())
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

/// One layer of the map, and how much of it to read.
#[derive(Clone, Copy)]
pub struct Layer<'a> {
    /// Such as "buildings/building".
    pub kind: &'a str,
    /// The column that says what a thing is, where it has no `class`.
    pub class: &'a str,
    pub names: bool,
    /// Without shapes everything is the smallest upright rectangle around it, and comes much faster.
    pub shapes: bool,
}

impl<'a> Layer<'a> {
    pub fn whole(kind: &'a str) -> Layer<'a> {
        Layer { kind, class: "taxonomy.primary", names: true, shapes: true }
    }
}

/// The newest map of the world. Its files are opened once, and then read in parts.
pub struct Atlas {
    web: ureq::Agent,
    /// Date of the map, such as "2026-12-16.0".
    pub release: String,
    lists: Mutex<HashMap<String, Arc<Vec<Bounds>>>>,
    files: Mutex<HashMap<String, Remote>>,
}

impl Atlas {
    pub fn newest() -> Result<Atlas, String> {
        let web = web::agent();
        let release = json(&web, &format!("{CATALOG}/catalog.json"))?["latest"].as_str().ok_or("the catalog has changed")?.to_owned();
        // It becomes part of an address, so it had better be a date.
        if !release.chars().all(|c| c.is_ascii_digit() || matches!(c, '-' | '.')) {
            return Err("the catalog has changed".into());
        }
        Ok(Atlas { web, release, lists: Default::default(), files: Default::default() })
    }

    /// Where on earth the files of a layer are, in order.
    fn list(&self, home: &str) -> Result<Arc<Vec<Bounds>>, String> {
        if let Some(l) = self.lists.lock().unwrap().get(home) {
            return Ok(l.clone());
        }
        let list = json(&self.web, &format!("{home}/collection.json"))?;
        let boxes = list["extent"]["spatial"]["bbox"].as_array().ok_or("the catalog has changed")?;
        // The first box is the whole world.
        let all = Arc::new(boxes.iter().skip(1).map(|area| std::array::from_fn(|i| area[i].as_f64().unwrap_or(f64::NAN))).collect::<Vec<Bounds>>());
        self.lists.lock().unwrap().insert(home.to_owned(), all.clone());
        Ok(all)
    }

    fn file(&self, home: &str, k: usize) -> Result<Remote, String> {
        let name = format!("{home}/{k:05}/{k:05}.json");
        if let Some(f) = self.files.lock().unwrap().get(&name) {
            return Ok(f.again());
        }
        let item = json(&self.web, &name)?;
        let aws = &item["assets"]["aws"];
        let url = aws["href"].as_str().ok_or("the catalog has changed")?;
        let size = aws["file:size"].as_u64().map_or_else(|| web::size(&self.web, url), Ok)?;
        let file = Remote::open(&self.web, url, size)?;
        self.files.lock().unwrap().insert(name, file.again());
        Ok(file)
    }

    /// Everything on a layer that touches one of the areas.
    pub fn read(&self, layer: Layer, areas: &[Bounds]) -> Result<Vec<Feature>, String> {
        self.read_as(layer, areas, Some)
    }

    /// The same, keeping only what is needed of each thing. A city can have a million buildings.
    pub fn read_as<T: Send>(&self, layer: Layer, areas: &[Bounds], keep: impl Fn(Feature) -> Option<T> + Sync) -> Result<Vec<T>, String> {
        let home = format!("{CATALOG}/{}/{}", self.release, layer.kind);
        let list = self.list(&home)?;
        let mut out = Vec::new();
        for (k, f) in list.iter().enumerate() {
            if areas.iter().all(|b| f[0] > b[2] || f[2] < b[0] || f[1] > b[3] || f[3] < b[1]) {
                continue;
            }
            let file = self.file(&home, k)?;
            let table = SerializedFileReader::new(file.again()).map_err(|e| e.to_string())?;
            let groups: Vec<usize> = (0..table.num_row_groups()).filter(|&g| areas.iter().any(|&b| near(table.metadata().row_group(g), b))).collect();
            // What was read of one group is of no use for the next.
            for part in web::several(&groups, 4, |&g| rows(&file.again(), g, layer, areas, &keep)) {
                out.extend(part?);
            }
        }
        Ok(out)
    }
}

fn rows<T>(file: &Remote, g: usize, layer: Layer, areas: &[Bounds], keep: impl Fn(Feature) -> Option<T>) -> Result<Vec<T>, String> {
    let table = SerializedFileReader::new(file.clone()).map_err(|e| e.to_string())?;
    let group = table.get_row_group(g).map_err(|e| e.to_string())?;
    let get = |name: &str| read(file, &*group, name);
    let side = |name: &str| get(name)?.ok_or_else(|| format!("no {name} in the map"));
    let (x0, y0, x1, y1) = (side("bbox.xmin")?, side("bbox.ymin")?, side("bbox.xmax")?, side("bbox.ymax")?);
    let limits = |k: usize| Some([x0.number(k)?, y0.number(k)?, x1.number(k)?, y1.number(k)?]);
    let hit = |k: &usize| limits(*k).is_some_and(|[w, s, e, n]| areas.iter().any(|b| w <= b[2] && s <= b[3] && e >= b[0] && n >= b[1]));
    let wanted: Vec<usize> = (0..group.metadata().num_rows() as usize).filter(hit).collect();
    let mut out = Vec::new();
    if wanted.is_empty() {
        return Ok(out);
    }
    let shapes = if layer.shapes { Some(side("geometry")?) } else { None };
    let [group_of, class, other, height, floors, sure, below] = ["subtype", "class", layer.class, "height", "num_floors", "confidence", "level"].map(get);
    let (group_of, class, other, height, floors, sure, below) = (group_of?, class?, other?, height?, floors?, sure?, below?);
    let name = if layer.names { get("names.primary")? } else { None };
    let called = |k: usize| name.as_ref().and_then(|c| c.text(k));
    // That takes a few more seconds, so only where people write in other letters.
    let english = if wanted.iter().any(|&k| called(k).is_some_and(|n| !readable(&n))) { english(file, &*group)? } else { HashMap::new() };
    for k in wanted {
        // Tunnels and basements are out of sight.
        if below.as_ref().and_then(|c| c.number(k)).is_some_and(|v| v < 0.0) {
            continue;
        }
        let text = |c: &Option<Column>| c.as_ref().and_then(|c| c.text(k));
        let number = |c: &Option<Column>| c.as_ref().and_then(|c| c.number(k));
        let found = match &shapes {
            Some(s) => s.bytes(k).and_then(|b| shape(&mut { b })).unwrap_or_default(),
            None => {
                let [w, s, e, n] = limits(k).expect("it was in reach");
                vec![Shape::Area(vec![vec![[w, s], [e, s], [e, n], [w, n]]])]
            }
        };
        for shape in found {
            out.extend(keep(Feature { shape, group: text(&group_of).unwrap_or_default(), class: text(&class).or_else(|| text(&other)).unwrap_or_default(), name: called(k).filter(|n| readable(n)).or_else(|| english.get(&k).cloned()), height: number(&height), floors: number(&floors), sure: number(&sure) }));
        }
    }
    Ok(out)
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
    let atlas = Atlas::newest()?;
    let kinds = ["buildings/building", "transportation/segment", "base/water", "base/land_use", "base/land_cover", "base/land", "places/place"];
    let mut all = web::several(&kinds, kinds.len(), |kind| atlas.read(Layer::whole(kind), &[b])).into_iter();
    let mut next = || all.next().expect("one for each kind");
    Ok(Raw { buildings: next()?, roads: next()?, water: next()?, uses: next()?, cover: next()?, land: next()?, places: next()?, release: atlas.release.clone() })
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
