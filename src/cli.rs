//! JSON command line entry point. Never launches the desktop or a file picker.
use anyhow::{Context, Result, ensure};
use clap::{Args, Parser, Subcommand};
use photo_cut::{
    geometry::{Point, Warp},
    library::{Catalog, Item, Recipe, sidecar},
    media::{self, Export},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};
use tempfile::NamedTempFile;

#[derive(Parser)]
#[command(
    name = "photo-cut-cli",
    version,
    about = "PhotoCut · 无界面四点矫正。默认向 stdout 输出 UTF-8 JSON。",
    after_help = "退出码  0 成功 · 1 命令失败 · 2 参数错误 · 3 批次存在失败项\n示例  photo-cut-cli mark photo.jpg --points \"0,0 0,799 1199,799 1199,0\""
)]
struct Cli {
    /// 缩进输出 JSON
    #[arg(long, global = true)]
    pretty: bool,
    /// 校验输入并报告计划，不创建目录、不写入文件
    #[arg(long, global = true)]
    dry_run: bool,
    #[command(subcommand)]
    command: Action,
}

#[derive(Args)]
struct Inputs {
    /// 图片、文件夹或两者的组合
    #[arg(required = true, value_name = "PATH")]
    paths: Vec<PathBuf>,
    /// 包含子目录
    #[arg(long, short)]
    recursive: bool,
}

#[derive(Subcommand)]
enum Action {
    /// 列出版本、坐标约定、格式和退出码
    Capabilities,
    /// 扫描文件和已有标记；默认不解码原图
    Scan {
        #[command(flatten)]
        input: Inputs,
        /// 逐张解码并核对校验值
        #[arg(long)]
        verify: bool,
    },
    /// 读取原图尺寸、校验值、标记与矫正输出尺寸
    Inspect { image: PathBuf },
    /// 保存 1 至 4 个标记点，或单独修改收藏状态
    Mark {
        image: PathBuf,
        /// "x,y x,y ..."，依次为左上、左下、右下、右上
        #[arg(long, required_unless_present = "starred")]
        points: Option<String>,
        /// 使用 0 到 1 的相对坐标
        #[arg(long, requires = "points")]
        normalized: bool,
        #[arg(long)]
        starred: Option<bool>,
        /// 仅在原图匹配时写入
        #[arg(long)]
        expect_crc32: Option<String>,
    },
    /// 清空标记，保留收藏和关联信息
    Clear {
        image: PathBuf,
        #[arg(long)]
        expect_crc32: Option<String>,
    },
    /// 读取 JSON 数组批量写入不同的标记；默认读取 stdin
    Apply {
        #[arg(short, long, default_value = "-")]
        input: PathBuf,
    },
    /// 按相对位置同步模板标记，保留目标收藏
    Sync {
        source: PathBuf,
        #[command(flatten)]
        input: Inputs,
        /// 允许替换目标图已有的非空标记
        #[arg(long)]
        overwrite: bool,
    },
    /// 生成最长边 1600 px 的 PNG 矫正预览，不修改标记
    Preview {
        image: PathBuf,
        #[arg(long, short)]
        output: PathBuf,
        /// 临时使用这一组四角，无需先保存
        #[arg(long)]
        points: Option<String>,
        #[arg(long, requires = "points")]
        normalized: bool,
    },
    /// 批量导出，未标记图按原尺寸转格式，未完成的标记会跳过
    Export {
        #[command(flatten)]
        input: Inputs,
        /// 输出文件夹，默认为各自原图所在目录
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(short,long,default_value="jpg",value_parser=["jpg","jpeg","png","webp","tiff","tif","bmp","gif","tga","qoi"],ignore_case=true)]
        format: String,
        #[arg(long,default_value_t=95,value_parser=clap::value_parser!(u8).range(1..=100))]
        quality: u8,
        /// 指定连续编号起点，默认使用原文件名加 _cut
        #[arg(long)]
        start: Option<u32>,
        #[arg(long)]
        only_marked: bool,
        #[arg(long)]
        only_starred: bool,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    path: PathBuf,
    points: Option<Vec<Point>>,
    #[serde(default)]
    normalized: bool,
    starred: Option<bool>,
    expect_crc32: Option<String>,
}

fn parse_points(input: &str) -> Result<Vec<Point>> {
    let points = input
        .split_whitespace()
        .map(|pair| {
            let (x, y) = pair.split_once(',').context("每个点需要 x,y 格式")?;
            Ok(Point {
                x: x.parse()?,
                y: y.parse()?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    ensure!(!points.is_empty(), "标记不能为空，请使用 clear 清空");
    Ok(points)
}

fn pixels(mut points: Vec<Point>, normalized: bool, size: (u32, u32)) -> Result<Vec<Point>> {
    if normalized {
        for p in &mut points {
            ensure!(p.inside((2, 2)), "相对坐标必须在 0 到 1 之间");
            *p = p.rescale((2, 2), size);
        }
    }
    Ok(points)
}

fn change(c: Change, dry: bool) -> Result<Value> {
    ensure!(
        c.points.is_some() || c.starred.is_some(),
        "需要 points 或 starred"
    );
    let mut item = Item::at(&c.path)?;
    let source = item.verified_frame()?.source;
    if let Some(expected) = c.expect_crc32 {
        ensure!(
            source.crc32.eq_ignore_ascii_case(&expected),
            "原图校验值不匹配"
        );
    }
    let points = match c.points {
        Some(points) => pixels(points, c.normalized, source.size())?,
        None => item.points().to_vec(),
    };
    let recipe = Recipe::new(source, points, c.starred.unwrap_or(item.starred()))?;
    if !dry {
        item.apply(recipe.clone())?;
    }
    Ok(json!({"path":item.path,"sidecar":sidecar(&item.path),"recipe":recipe}))
}

fn inspect(item: &Item) -> Result<Value> {
    let source = item.verified_frame()?.source;
    let output = match item.points().len() {
        4 => Some(Warp::new(item.points(), source.size())?.size),
        0 => Some(source.size()),
        _ => None,
    };
    Ok(
        json!({"path":item.path,"source":source,"sidecar":sidecar(&item.path),"recipe":item.recipe,"output_size":output}),
    )
}

#[derive(Default)]
struct Batch {
    results: Vec<Value>,
    errors: Vec<Value>,
    skipped: Vec<Value>,
}
impl Batch {
    fn record(&mut self, path: &Path, data: Result<Value>) {
        match data {
            Ok(v) => self.results.push(v),
            Err(e) => self
                .errors
                .push(json!({"path":path,"message":format!("{e:#}")})),
        }
    }
    fn skip(&mut self, item: &Item, reason: &str) {
        self.skipped.push(json!({"path":item.path,"reason":reason}));
    }
    fn finish(self) -> Value {
        json!({"succeeded":self.results.len(),"failed":self.errors.len(),"skipped":self.skipped.len(),
            "results":self.results,"errors":self.errors,"skips":self.skipped})
    }
}
fn collect(input: Inputs) -> (Batch, Vec<Item>) {
    let list = Catalog::default().add(input.paths, input.recursive);
    let mut b = Batch::default();
    for issue in list.issues {
        b.errors.push(json!({"message":issue}));
    }
    (b, list.items)
}

fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

fn execute(action: Action, dry: bool) -> Result<Value> {
    match action {
        Action::Capabilities => Ok(json!({
            "version":env!("CARGO_PKG_VERSION"),
            "schema_version":1,"sidecar_suffix":".photocut.json",
            "coordinates":"oriented_pixel_centers","order":["top_left","bottom_left","bottom_right","top_right"],
            "import":media::EXTENSIONS,"export":["jpg","png","webp","tiff","bmp","gif","tga","qoi"],
            "exit_codes":{"0":"ok","1":"error","2":"usage","3":"batch_errors"}
        })),
        Action::Inspect { image } => inspect(&Item::at(&image)?),
        Action::Scan { input, verify } => {
            let (mut batch, items) = collect(input);
            for item in items {
                let result = if verify {
                    inspect(&item)
                } else if let Some(warning) = &item.warning {
                    Err(anyhow::anyhow!("{warning}"))
                } else {
                    Ok(json!({"path":item.path,"sidecar":sidecar(&item.path),"recipe":item.recipe}))
                };
                batch.record(&item.path, result);
            }
            Ok(batch.finish())
        }
        Action::Mark {
            image,
            points,
            normalized,
            starred,
            expect_crc32,
        } => change(
            Change {
                path: image,
                points: points.as_deref().map(parse_points).transpose()?,
                normalized,
                starred,
                expect_crc32,
            },
            dry,
        ),
        Action::Clear {
            image,
            expect_crc32,
        } => change(
            Change {
                path: image,
                points: Some(vec![]),
                normalized: false,
                starred: None,
                expect_crc32,
            },
            dry,
        ),
        Action::Apply { input } => {
            let mut data = Vec::new();
            if input == Path::new("-") {
                io::stdin().read_to_end(&mut data)?;
            } else {
                data = fs::read(input)?;
            }
            let entries: Vec<Change> =
                serde_json::from_slice(data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&data))?;
            let mut batch = Batch::default();
            for c in entries {
                let path = c.path.clone();
                batch.record(&path, change(c, dry));
            }
            Ok(batch.finish())
        }
        Action::Sync {
            source,
            input,
            overwrite,
        } => {
            let template = Item::at(&source)?;
            template.verified_frame()?;
            ensure!(template.points().len() == 4, "模板需要四个已保存的角点");
            let (mut batch, items) = collect(input);
            for mut item in items {
                if item.path == template.path {
                    batch.skip(&item, "source");
                    continue;
                }
                if !overwrite && !item.points().is_empty() {
                    batch.skip(&item, "existing_marks");
                    continue;
                }
                let result = item.scaled_recipe(&template).and_then(|recipe| {
                    if !dry {
                        item.apply(recipe.clone())?;
                    }
                    Ok(json!({"path":item.path,"sidecar":sidecar(&item.path),"recipe":recipe}))
                });
                batch.record(&item.path, result);
            }
            Ok(batch.finish())
        }
        Action::Preview {
            image,
            output,
            points,
            normalized,
        } => {
            ensure!(
                output
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("png")),
                "预览输出需要 .png 扩展名"
            );
            ensure!(!output.try_exists()?, "预览目标已存在");
            let item = Item::at(&image)?;
            let frame = item.verified_frame()?;
            let points = match points {
                Some(s) => pixels(parse_points(&s)?, normalized, frame.source.size())?,
                None => item.points().to_vec(),
            };
            let (bytes, size) = frame.preview(&points)?;
            if !dry {
                fs::create_dir_all(parent(&output))?;
                let mut file = NamedTempFile::new_in(parent(&output))?;
                file.write_all(&bytes)?;
                file.persist_noclobber(&output)?;
            }
            Ok(json!({"path":item.path,"output":std::path::absolute(output)?,"full_size":size}))
        }
        Action::Export {
            input,
            output,
            format,
            quality,
            start,
            only_marked,
            only_starred,
        } => {
            let format = match format.to_ascii_lowercase().as_str() {
                "jpeg" => "jpg",
                "tif" => "tiff",
                ext => ext,
            }
            .to_owned();
            let folder = output.as_deref().map(std::path::absolute).transpose()?;
            if let Some(dir) = &folder {
                ensure!(!dir.try_exists()? || dir.is_dir(), "输出位置必须是文件夹");
            }
            let (mut batch, items) = collect(input);
            for item in items {
                if let Some(warning) = &item.warning {
                    batch.record(&item.path, Err(anyhow::anyhow!("{warning}")));
                    continue;
                }
                if only_starred && !item.starred() {
                    batch.skip(&item, "not_starred");
                    continue;
                }
                if only_marked && item.points().is_empty() {
                    batch.skip(&item, "unmarked");
                    continue;
                }
                if (1..4).contains(&item.points().len()) {
                    batch.skip(&item, "partial");
                    continue;
                }
                let result = (|| -> Result<Value> {
                    let number = start
                        .map(|s| {
                            s.checked_add(batch.results.len() as u32)
                                .context("编号溢出")
                        })
                        .transpose()?;
                    let dir = folder.as_deref().unwrap_or_else(|| parent(&item.path));
                    if dry {
                        let plan = inspect(&item)?;
                        return Ok(
                            json!({"path":item.path,"folder":dir,"number":number,"format":format,"output_size":plan["output_size"]}),
                        );
                    }
                    fs::create_dir_all(dir)?;
                    let path = item.export(
                        Some(dir),
                        &Export {
                            format: format.clone(),
                            quality,
                            number,
                        },
                    )?;
                    Ok(json!({"path":item.path,"output":path}))
                })();
                batch.record(&item.path, result);
            }
            Ok(batch.finish())
        }
    }
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(e) if !e.use_stderr() => {
            let _ = e.print();
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            println!(
                "{}",
                json!({"schema_version":1,"ok":false,"error":e.to_string()})
            );
            return ExitCode::from(2);
        }
    };
    let (code, body) = match execute(cli.command, cli.dry_run) {
        Ok(data) => {
            let ok = data["failed"].as_u64().unwrap_or_default() == 0;
            (
                if ok { 0 } else { 3 },
                json!({"schema_version":1,"ok":ok,"dry_run":cli.dry_run,"data":data}),
            )
        }
        Err(e) => (
            1,
            json!({"schema_version":1,"ok":false,"error":format!("{e:#}")}),
        ),
    };
    let mut out = io::stdout().lock();
    let write = if cli.pretty {
        serde_json::to_writer_pretty(&mut out, &body)
    } else {
        serde_json::to_writer(&mut out, &body)
    };
    if write.is_err() || writeln!(out).is_err() {
        return ExitCode::FAILURE;
    }
    ExitCode::from(code)
}
