#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use photo_cut::{geometry, library, media};

use anyhow::{Context, Result, ensure};
use geometry::Point;
use library::{Catalog, Item};
use media::{Export, Frame};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::{Theme, WindowBuilder},
};
use wry::{
    DragDropEvent, WebViewBuilder,
    http::{Request, Response},
};

#[derive(Default)]
struct Studio {
    catalog: Mutex<Catalog>,
    thumbnails: Mutex<Thumbnails>,
    current: Mutex<Option<(usize, Arc<Frame>)>>,
    pending: Mutex<Vec<PathBuf>>,
    output: Mutex<Option<PathBuf>>,
}

#[derive(Default)]
struct Thumbnails {
    entries: VecDeque<(usize, Vec<u8>)>,
    used: usize,
}

impl Thumbnails {
    // Bound both the payload and the lookup cost for very large folders.
    fn get(&mut self, id: usize) -> Option<Vec<u8>> {
        let index = self.entries.iter().position(|(key, _)| *key == id)?;
        let entry = self.entries.remove(index)?;
        let data = entry.1.clone();
        self.entries.push_back(entry);
        Some(data)
    }
    fn insert(&mut self, id: usize, data: Vec<u8>) {
        self.used += data.len();
        self.entries.push_back((id, data));
        while self.used > 48 * 1024 * 1024 || self.entries.len() > 1000 {
            if let Some((_, old)) = self.entries.pop_front() {
                self.used -= old.len();
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
enum Command {
    Import {
        mode: String,
        recursive: bool,
    },
    Save {
        id: usize,
        points: Vec<Point>,
        starred: bool,
    },
    Reload {
        id: usize,
    },
    Copy {
        id: usize,
        from: usize,
    },
    Folder,
    Export {
        id: usize,
        options: Export,
        original_dir: bool,
    },
}

type Reply = Response<Vec<u8>>;

fn reply(mime: &str, body: Vec<u8>) -> Reply {
    Response::builder().header("Content-Type",mime)
        .header("Cache-Control","no-store")
        .header("Content-Security-Policy","default-src 'self'; img-src 'self' blob: data:; style-src 'self' 'unsafe-inline'; object-src 'none'; base-uri 'none'; frame-src 'none'")
        .body(body).unwrap()
}

impl Studio {
    fn item(&self, id: usize) -> Result<Arc<Mutex<Item>>> {
        self.catalog.lock().unwrap().item(id)
    }
    fn api(&self, cmd: Command) -> Result<serde_json::Value> {
        Ok(match cmd {
            Command::Import { mode, recursive } => {
                let files = match mode.as_str() {
                    "pending" => std::mem::take(&mut *self.pending.lock().unwrap()),
                    "files" => rfd::FileDialog::new()
                        .set_title("导入照片")
                        .add_filter("图片", media::EXTENSIONS)
                        .pick_files()
                        .unwrap_or_default(),
                    "folder" => rfd::FileDialog::new()
                        .set_title("添加资源文件夹")
                        .pick_folder()
                        .into_iter()
                        .collect(),
                    _ => anyhow::bail!("无效的导入方式"),
                };
                if files.is_empty() {
                    return Ok(json!(null));
                }
                let imported = self.catalog.lock().unwrap().add(files, recursive);
                *self.thumbnails.lock().unwrap() = Thumbnails::default();
                *self.current.lock().unwrap() = None;
                json!(imported)
            }
            Command::Folder => {
                let folder = rfd::FileDialog::new()
                    .set_title("选择导出文件夹")
                    .pick_folder();
                if folder.is_some() {
                    *self.output.lock().unwrap() = folder.clone();
                }
                json!(folder)
            }
            Command::Save {
                id,
                points,
                starred,
            } => {
                let item = self.item(id)?;
                let mut item = item.lock().unwrap();
                item.save(points, starred)?;
                json!(*item)
            }
            Command::Reload { id } => {
                let item = self.item(id)?;
                let mut item = item.lock().unwrap();
                *item = Item::new(id, item.path.clone());
                *self.current.lock().unwrap() = None;
                *self.thumbnails.lock().unwrap() = Thumbnails::default();
                json!(*item)
            }
            Command::Copy { id, from } => {
                ensure!(id != from, "请选择另一张目标照片");
                let other = self.item(from)?.lock().unwrap().clone();
                let item = self.item(id)?;
                let mut item = item.lock().unwrap();
                item.copy_from(&other)?;
                json!(*item)
            }
            Command::Export {
                id,
                options,
                original_dir,
            } => {
                let folder = self.output.lock().unwrap().clone();
                ensure!(original_dir || folder.is_some(), "请先选择输出目录");
                let item = self.item(id)?.lock().unwrap().clone();
                json!(item.export(
                    if original_dir {
                        None
                    } else {
                        folder.as_deref()
                    },
                    &options
                )?)
            }
        })
    }
    fn serve(&self, req: Request<Vec<u8>>) -> Result<Reply> {
        let path = req.uri().path();
        let asset = |mime: &str, bytes: &[u8]| reply(mime, bytes.to_vec());
        match path {
            "/" | "/index.html" => {
                return Ok(asset(
                    "text/html; charset=utf-8",
                    include_bytes!("../ui/index.html"),
                ));
            }
            "/style.css" => {
                return Ok(asset(
                    "text/css; charset=utf-8",
                    include_bytes!("../ui/style.css"),
                ));
            }
            "/app.js" => {
                return Ok(asset(
                    "text/javascript; charset=utf-8",
                    include_bytes!("../ui/app.js"),
                ));
            }
            "/icons.js" => {
                return Ok(asset(
                    "text/javascript; charset=utf-8",
                    include_bytes!("../ui/icons.js"),
                ));
            }
            "/api" => {
                ensure!(req.method() == "POST", "无效的请求");
                let data = self.api(serde_json::from_slice(req.body())?)?;
                return Ok(reply("application/json", serde_json::to_vec(&data)?));
            }
            _ => (),
        }
        let (kind, id) = path
            .trim_start_matches('/')
            .split_once('/')
            .context("未知资源")?;
        let id = id.parse::<usize>()?;
        match kind {
            "thumb" => {
                if let Some(bytes) = self.thumbnails.lock().unwrap().get(id) {
                    return Ok(reply("image/png", bytes));
                }
                let path = self.item(id)?.lock().unwrap().path.clone();
                let bytes = media::thumbnail(&path)?;
                self.thumbnails.lock().unwrap().insert(id, bytes.clone());
                Ok(reply("image/png", bytes))
            }
            "image" => {
                let item = self.item(id)?;
                let mut item = item.lock().unwrap();
                let frame = Arc::new(item.open()?);
                let readonly = item.warning.is_some();
                drop(item);
                let mut response = reply("image/png", frame.display()?);
                let s = &frame.source;
                let meta = json!([s.width, s.height, s.bytes, readonly]);
                response
                    .headers_mut()
                    .insert("x-photo", meta.to_string().parse()?);
                *self.current.lock().unwrap() = Some((id, frame));
                Ok(response)
            }
            "preview" => {
                let points: Vec<Point> = serde_json::from_slice(req.body())?;
                let cache = self.current.lock().unwrap().clone();
                let frame = if let Some((cached, frame)) = cache
                    && cached == id
                {
                    frame
                } else {
                    Arc::new(self.item(id)?.lock().unwrap().open()?)
                };
                let (png, size) = frame.preview(&points)?;
                let mut response = reply("image/png", png);
                response
                    .headers_mut()
                    .insert("x-photo", json!(size).to_string().parse()?);
                Ok(response)
            }
            _ => anyhow::bail!("未知资源"),
        }
    }
}

enum UiEvent {
    Dropped,
    Dragging(bool),
    Exit,
}

fn main() {
    if let Err(e) = run() {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("PhotoCut")
            .set_description(format!("无法启动，请检查 WebView2 运行时。\n{e:#}"))
            .show();
    }
}

fn run() -> Result<()> {
    let events = EventLoopBuilder::<UiEvent>::with_user_event().build();
    let size = events
        .primary_monitor()
        .map(|screen| {
            let size = screen.size().to_logical::<f64>(screen.scale_factor());
            LogicalSize::new(
                (size.width - 72.).clamp(960., 1440.),
                (size.height - 112.).clamp(620., 920.),
            )
        })
        .unwrap_or(LogicalSize::new(1200., 780.));
    let logo = image::load_from_memory(include_bytes!("../ui/photocut.ico"))?.into_rgba8();
    let icon = tao::window::Icon::from_rgba(logo.to_vec(), logo.width(), logo.height())?;
    let window = WindowBuilder::new()
        .with_title("PhotoCut  ·  四点透视矫正")
        .with_window_icon(Some(icon))
        .with_inner_size(size)
        .with_min_inner_size(LogicalSize::new(960., 620.))
        .with_theme(Some(Theme::Dark))
        .build(&events)?;
    let studio = Arc::new(Studio::default());
    *studio.pending.lock().unwrap() = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let drop_state = studio.clone();
    let drop_proxy = events.create_proxy();
    let close_proxy = events.create_proxy();
    // Keep large thumbnail queues separate from editing, saves and native dialogs.
    let thumbs = rayon::ThreadPoolBuilder::new().num_threads(2).build()?;
    let work = rayon::ThreadPoolBuilder::new().num_threads(4).build()?;
    let directory =
        std::env::var_os("LOCALAPPDATA").map(|base| PathBuf::from(base).join("PhotoCut/WebView2"));
    let mut web_context = wry::WebContext::new(directory);
    let builder = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_background_color((19, 21, 24, 255))
        .with_asynchronous_custom_protocol("photocut".into(), move |_, request, responder| {
            let studio = studio.clone();
            let pool = if request.uri().path().starts_with("/thumb/") {
                &thumbs
            } else {
                &work
            };
            pool.spawn_fifo(move || {
                let result = studio.serve(request).unwrap_or_else(|e| {
                    let mut response =
                        reply("text/plain; charset=utf-8", format!("{e:#}").into_bytes());
                    *response.status_mut() = wry::http::StatusCode::BAD_REQUEST;
                    response
                });
                responder.respond(result);
            });
        })
        .with_navigation_handler(|url| {
            [
                "http://photocut.localhost/",
                "photocut://localhost/",
                "about:blank",
            ]
            .contains(&url.as_str())
        })
        .with_drag_drop_handler(move |event| {
            let signal = match event {
                DragDropEvent::Drop { paths, .. } => {
                    drop_state.pending.lock().unwrap().extend(paths);
                    UiEvent::Dropped
                }
                DragDropEvent::Enter { .. } => UiEvent::Dragging(true),
                DragDropEvent::Leave => UiEvent::Dragging(false),
                _ => return true,
            };
            let _ = drop_proxy.send_event(signal);
            true
        })
        .with_ipc_handler(move |msg| {
            if msg.body() == "close" {
                let _ = close_proxy.send_event(UiEvent::Exit);
            }
        })
        .with_url("photocut://localhost/");
    #[cfg(windows)]
    let builder = wry::WebViewBuilderExtWindows::with_browser_accelerator_keys(builder, false);
    let webview = builder.build(&window)?;
    events.run(move |event, _, flow| {
        let _keep_alive = (&window, &web_context);
        *flow = ControlFlow::Wait;
        let script = match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => "window.closeStudio ? window.closeStudio() : window.ipc.postMessage('close')",
            Event::UserEvent(UiEvent::Dropped) => "window.receiveDrop?.()",
            Event::UserEvent(UiEvent::Dragging(show)) => {
                if show {
                    "document.body.classList.add('dragging')"
                } else {
                    "document.body.classList.remove('dragging')"
                }
            }
            Event::UserEvent(UiEvent::Exit) => {
                *flow = ControlFlow::Exit;
                return;
            }
            _ => return,
        };
        if webview.evaluate_script(script).is_err() {
            *flow = ControlFlow::Exit;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::fs;

    fn send(studio: &Studio, payload: Value) -> Result<Value> {
        let request = Request::post("/api").body(serde_json::to_vec(&payload)?)?;
        let response = studio.serve(request)?;
        Ok(serde_json::from_slice(response.body())?)
    }
    #[test]
    fn desktop_protocol_handles_assets_edits_and_external_conflict() -> Result<()> {
        let studio = Studio::default();
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("原图.png");
        image::RgbaImage::new(80, 60).save(&path)?;
        studio.pending.lock().unwrap().push(path.clone());
        let list = send(
            &studio,
            json!({"cmd":"import","mode":"pending","recursive":true}),
        )?;
        assert_eq!(list["items"][0]["id"], 0);
        for route in [
            "/",
            "/icons.js",
            "/app.js",
            "/style.css",
            "/thumb/0",
            "/image/0",
        ] {
            let response = studio.serve(Request::get(route).body(vec![])?)?;
            assert!(!response.body().is_empty());
            if route == "/image/0" {
                let meta: Value = serde_json::from_str(response.headers()["x-photo"].to_str()?)?;
                assert_eq!(meta[0], 80);
                assert_eq!(meta[3], false);
            }
        }
        let points = json!([{"x":1,"y":2},{"x":1,"y":51},{"x":70,"y":51},{"x":70,"y":2}]);
        let save = json!({"cmd":"save","id":0,"points":points,"starred":false});
        send(&studio, save.clone())?;
        let preview =
            studio.serve(Request::post("/preview/0").body(serde_json::to_vec(&points)?)?)?;
        assert_eq!(preview.headers()["x-photo"], "[70,50]");
        let output = send(
            &studio,
            json!({"cmd":"export","id":0,"original_dir":true,"options":{"format":"png","quality":90}}),
        )?;
        assert_eq!(image::image_dimensions(output.as_str().unwrap())?, (70, 50));
        // Simulate a second process writing to the same sidecar.
        let mut external = Item::at(&path)?;
        external.open()?;
        external.save(vec![], true)?;
        assert!(send(&studio, save).is_err());
        let refreshed = send(&studio, json!({"cmd":"reload","id":0}))?;
        assert_eq!(refreshed["recipe"]["starred"], true);
        assert_eq!(refreshed["recipe"]["points"], json!([]));
        fs::write(library::sidecar(&path), "broken")?;
        let blocked = send(&studio, json!({"cmd":"reload","id":0}))?;
        assert!(blocked["warning"].is_string());
        Ok(())
    }
}
