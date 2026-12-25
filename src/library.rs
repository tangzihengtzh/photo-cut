use crate::geometry::{Point, Warp};
use crate::media::{self, Export, Frame, Source};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tempfile::NamedTempFile;
use walkdir::WalkDir;

const ORDER: &str = "top_left,bottom_left,bottom_right,top_right";
const SPACE: &str = "oriented_pixel_centers";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recipe {
    version: u32,
    source: Source,
    coordinate_space: String,
    order: String,
    points: Vec<Point>,
    starred: bool,
}

impl Recipe {
    pub fn new(source: Source, points: Vec<Point>, starred: bool) -> Result<Self> {
        ensure!(
            points.len() <= 4 && points.iter().all(|p| p.inside(source.size())),
            "标记点超出范围"
        );
        if points.len() == 4 {
            Warp::new(&points, source.size())?;
        }
        Ok(Self {
            version: 1,
            source,
            order: ORDER.into(),
            coordinate_space: SPACE.into(),
            points,
            starred,
        })
    }
}

pub fn sidecar(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".photocut.json");
    name.into()
}

fn read_recipe(path: &Path) -> Result<Option<Recipe>> {
    let file = sidecar(path);
    match file.metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
        Ok(m) => ensure!(m.len() < 65536, "标记文件过大"),
    }
    let data: Recipe = serde_json::from_slice(&fs::read(file)?).context("标记文件损坏")?;
    ensure!(
        data.version == 1 && data.order == ORDER && data.coordinate_space == SPACE,
        "不支持此标记版本"
    );
    let s = &data.source;
    ensure!(
        s.name == path.file_name().unwrap().to_string_lossy() && path.metadata()?.len() == s.bytes,
        "标记与原图不匹配"
    );
    Ok(Some(Recipe::new(data.source, data.points, data.starred)?))
}

#[derive(Clone, Serialize)]
pub struct Item {
    pub id: usize,
    pub path: PathBuf,
    pub recipe: Option<Recipe>,
    pub warning: Option<String>,
    #[serde(skip)]
    opened: Option<Source>,
}

impl Item {
    pub fn at(path: &Path) -> Result<Self> {
        Ok(Self::new(0, std::path::absolute(path)?))
    }
    pub fn points(&self) -> &[Point] {
        self.recipe.as_ref().map_or(&[], |r| r.points.as_slice())
    }
    pub fn starred(&self) -> bool {
        self.recipe.as_ref().is_some_and(|r| r.starred)
    }
    pub fn verified_frame(&self) -> Result<Frame> {
        let frame = Frame::read(&self.path)?;
        self.check_source(&frame.source)?;
        self.check_disk()?;
        Ok(frame)
    }
    pub fn new(id: usize, path: PathBuf) -> Self {
        let (recipe, warning) = match read_recipe(&path) {
            Ok(r) => (r, None),
            Err(e) => (None, Some(format!("{e:#}"))),
        };
        Self {
            id,
            path,
            recipe,
            warning,
            opened: None,
        }
    }
    fn check_source(&self, s: &Source) -> Result<()> {
        if let Some(warning) = &self.warning {
            anyhow::bail!("{warning}")
        }
        ensure!(
            self.recipe.as_ref().is_none_or(|r| r.source == *s)
                && self.opened.as_ref().is_none_or(|old| old == s),
            "原图内容已变更，无法沿用旧标记"
        );
        Ok(())
    }
    pub fn open(&mut self) -> Result<Frame> {
        let frame = Frame::read(&self.path)?;
        if let Err(e) = self.check_source(&frame.source) {
            self.warning = Some(e.to_string());
        }
        self.opened = Some(frame.source.clone());
        Ok(frame)
    }
    fn check_disk(&self) -> Result<()> {
        ensure!(
            self.recipe == read_recipe(&self.path)?,
            "标记文件已被其他程序修改，请重新导入"
        );
        Ok(())
    }
    fn store(&mut self, next: Recipe) -> Result<()> {
        self.check_source(&next.source)?;
        self.check_disk()?;
        let mut temp =
            NamedTempFile::new_in(self.path.parent().unwrap()).context("原图目录不可写")?;
        serde_json::to_writer_pretty(&mut temp, &next)?;
        temp.write_all(b"\n")?;
        temp.as_file().sync_all()?;
        let dest = sidecar(&self.path);
        if self.recipe.is_none() {
            temp.persist_noclobber(dest)?;
        } else {
            temp.persist(dest)?;
        }
        self.recipe = Some(next);
        Ok(())
    }
    pub fn save(&mut self, points: Vec<Point>, starred: bool) -> Result<()> {
        let s = self.opened.as_ref().context("请先打开图片")?;
        let next = Recipe::new(s.clone(), points, starred)?;
        media::verify_file(&self.path, s)?;
        self.store(next)
    }
    pub fn scaled_recipe(&self, other: &Item) -> Result<Recipe> {
        let template = other.recipe.as_ref().context("没有可复制的标记")?;
        other.check_source(&template.source)?;
        other.check_disk()?;
        ensure!(template.points.len() == 4, "请先完成四角标记");
        let frame = self.verified_frame()?;
        let points = template
            .points
            .iter()
            .map(|p| p.rescale(template.source.size(), frame.source.size()))
            .collect();
        Recipe::new(frame.source, points, self.starred())
    }
    pub fn apply(&mut self, next: Recipe) -> Result<()> {
        media::verify_file(&self.path, &next.source)?;
        self.store(next)
    }
    pub fn copy_from(&mut self, other: &Item) -> Result<()> {
        self.apply(self.scaled_recipe(other)?)
    }
    pub fn export(&self, folder: Option<&Path>, options: &Export) -> Result<PathBuf> {
        media::export(
            self.verified_frame()?,
            self.points(),
            folder.unwrap_or_else(|| self.path.parent().unwrap()),
            options,
        )
    }
}

#[derive(Default)]
pub struct Catalog {
    ids: HashMap<PathBuf, usize>,
    items: Vec<Arc<Mutex<Item>>>,
}

#[derive(Serialize, Default)]
pub struct Import {
    pub items: Vec<Item>,
    pub skipped: usize,
    pub issues: Vec<String>,
}

impl Catalog {
    pub fn item(&self, id: usize) -> Result<Arc<Mutex<Item>>> {
        self.items.get(id).cloned().context("资源不存在")
    }
    pub fn add(&mut self, paths: Vec<PathBuf>, recursive: bool) -> Import {
        let mut result = Import::default();
        let mut files = vec![];
        for path in paths {
            let walk = WalkDir::new(path).max_depth(if recursive { usize::MAX } else { 1 });
            for entry in walk {
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(e) => {
                        result.issues.push(e.to_string());
                        result.skipped += 1;
                        continue;
                    }
                };
                let path = entry.path();
                if !entry.file_type().is_file() {
                    continue;
                }
                let ext = path
                    .extension()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_ascii_lowercase();
                if !media::EXTENSIONS.contains(&ext.as_str()) {
                    if entry.depth() == 0 {
                        result.skipped += 1;
                        result
                            .issues
                            .push(format!("不支持的文件扩展名 · {}", path.display()));
                    }
                    continue;
                }
                match std::path::absolute(path) {
                    Ok(absolute) => files.push(absolute),
                    Err(e) => {
                        result.skipped += 1;
                        result.issues.push(e.to_string());
                    }
                }
            }
        }
        files.sort();
        files.dedup();
        for path in files {
            // A new import is also an explicit refresh after edits made by a CLI process.
            let id = *self.ids.entry(path.clone()).or_insert(self.items.len());
            let item = Item::new(id, path);
            if id == self.items.len() {
                self.items.push(Arc::new(Mutex::new(item.clone())));
            } else {
                *self.items[id].lock().unwrap() = item.clone();
            }
            result.items.push(item);
        }
        result
    }
}
