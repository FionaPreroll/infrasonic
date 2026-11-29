// SPDX-License-Identifier: GPL-3.0-only
//! The visualizer worker: the visualizer in a worker of its own, so that rendering never holds up
//! the audio worker, and a preset that brings the renderer down takes nothing else with it (a
//! panic ends a WebAssembly program). It renders with WebGPU into the canvas the page hands over,
//! a frame per `requestAnimationFrame` while the page shows it, from the audio the audio worker
//! sends over a port: what it gave the worklet, and how long until that is heard.

// The visualizer shares collections across threads natively; this worker has one thread, so
// its archives (over browser files) need not be `Send`.
#![allow(clippy::arc_with_non_send_sync)]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use infrasonic_engine::output::OutputSpec;
use infrasonic_engine::scope::Scope;
use infrasonic_visualizer::{Archive, Collections, Limits, ReadAt, Visualizer};
use js_sys::{Float32Array, Reflect, Uint8Array};
use sha2::Digest;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    Blob, DedicatedWorkerGlobalScope, File, FileReaderSync, FileSystemDirectoryHandle,
    FileSystemFileHandle, MessageEvent, MessagePort, OffscreenCanvas, Response,
};

use crate::bundle::{MAX_ARCHIVE, check, hex};
use crate::presets::{STORE_DIR, cover_colours};
use crate::protocol::{FromVisualizer, Source, Storing, ToVisualizer, parse};
use crate::store::bundle_file;

/// The largest archive fetched into memory (the starter presets have 70 kB).
const MAX_FETCHED: usize = 8 << 20;
/// Side of the picture the cover's colours are taken from.
const COVER_SIDE: u32 = 48;

type Handler = Closure<dyn FnMut(MessageEvent)>;

struct State {
    vis: Rc<Visualizer>,
    scope: Arc<Scope>,
    spec: Option<OutputSpec>,
    visible: bool,
    scheduled: bool,
    /// What the page was told last.
    reported: (Option<String>, bool, Option<String>),
    /// Bumped by every `Collections`, so that a slow load does not win over a newer one.
    loading: u32,
    /// Keeps the audio port and its handler.
    _audio: Option<(MessagePort, Handler)>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static FRAME: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) };
}

fn scope() -> DedicatedWorkerGlobalScope {
    js_sys::global().unchecked_into()
}

fn post(m: &FromVisualizer) {
    let _ = scope().post_message(&JsValue::from_str(&m.to_json()));
}

fn js_err(e: JsValue) -> String {
    e.as_string()
        .or_else(|| {
            Reflect::get(&e, &"message".into())
                .ok()
                .and_then(|m| m.as_string())
        })
        .unwrap_or_else(|| format!("{e:?}"))
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.borrow_mut().as_mut().map(f))
}

/// Entry point of the worker program.
pub fn start() {
    console_error_panic_hook::set_once();
    let scope_ = Scope::new();
    let vis = Visualizer::new(Arc::clone(&scope_));
    vis.set_limits(Limits::phone());
    STATE.with(|s| {
        *s.borrow_mut() = Some(State {
            vis: Rc::new(vis),
            scope: scope_,
            spec: None,
            visible: false,
            scheduled: false,
            reported: (None, false, None),
            loading: 0,
            _audio: None,
        })
    });
    FRAME.with(|f| *f.borrow_mut() = Some(Closure::new(frame)));
    let on_message = Closure::<dyn FnMut(MessageEvent)>::new(|e: MessageEvent| {
        let data = e.data();
        // `{ msg: "<json>", canvas, port }` for Attach, `{ msg, file }` for Import, a JSON
        // string otherwise.
        let (text, extra) = match data.as_string() {
            Some(s) => (s, Extra::default()),
            None => {
                let get = |k: &str| Reflect::get(&data, &k.into()).ok();
                (
                    get("msg").and_then(|v| v.as_string()).unwrap_or_default(),
                    Extra {
                        canvas: get("canvas").and_then(|c| c.dyn_into().ok()),
                        port: get("port").and_then(|p| p.dyn_into().ok()),
                        file: get("file").and_then(|f| f.dyn_into().ok()),
                    },
                )
            }
        };
        if let Some(m) = parse::<ToVisualizer>(&text) {
            handle(m, extra);
        }
    });
    scope().set_onmessage(Some(on_message.as_ref().unchecked_ref()));
    on_message.forget();
}

/// What comes along with a message.
#[derive(Default)]
struct Extra {
    canvas: Option<OffscreenCanvas>,
    port: Option<MessagePort>,
    file: Option<File>,
}

fn handle(m: ToVisualizer, extra: Extra) {
    let Some(vis) = with_state(|s| Rc::clone(&s.vis)) else {
        return;
    };
    match m {
        ToVisualizer::Attach { width, height } => {
            if let Some(port) = extra.port {
                listen_to_audio(port);
            }
            if let Some(canvas) = extra.canvas {
                wasm_bindgen_futures::spawn_local(async move {
                    vis.attach_canvas(canvas, width, height).await;
                    report();
                });
            }
        }
        ToVisualizer::Resize { width, height } => vis.resize(width, height),
        ToVisualizer::Visible { on } => {
            with_state(|s| s.visible = on);
            schedule();
        }
        ToVisualizer::Collections { sources } => {
            let Some(n) = with_state(|s| {
                s.loading += 1;
                s.loading
            }) else {
                return;
            };
            wasm_bindgen_futures::spawn_local(async move {
                let (archives, failed) = open_all(&sources).await;
                if with_state(|s| s.loading) != Some(n) {
                    return;
                }
                vis.set_collections(Collections::archives(archives));
                post(&FromVisualizer::Presets {
                    ids: vis.presets(),
                    failed,
                });
            });
        }
        ToVisualizer::Settings { settings } => vis.set_settings(settings),
        ToVisualizer::Order { order } => vis.set_order(order),
        ToVisualizer::Next => vis.next(),
        ToVisualizer::Previous => vis.previous(),
        ToVisualizer::Show { id } => vis.show(&id),
        ToVisualizer::Hold { on } => {
            vis.hold(on);
            report();
        }
        ToVisualizer::Cover { url } => wasm_bindgen_futures::spawn_local(async move {
            let colours = match url {
                Some(u) => cover(&u).await.ok(),
                None => None,
            };
            post(&FromVisualizer::Cover { colours });
        }),
        ToVisualizer::Install {
            url,
            version,
            sha256,
            bytes,
        } => wasm_bindgen_futures::spawn_local(async move {
            let step = match install(&url, version, &sha256, bytes).await {
                Ok(presets) => Storing::Installed { version, presets },
                Err(reason) => Storing::Failed { reason },
            };
            post(&FromVisualizer::Storing { step });
        }),
        ToVisualizer::Import { name } => {
            let Some(file) = extra.file else { return };
            wasm_bindgen_futures::spawn_local(async move {
                let step = match import(file).await {
                    Ok((stored, presets)) => Storing::Imported {
                        name,
                        stored,
                        presets,
                    },
                    Err(reason) => Storing::Failed { reason },
                };
                post(&FromVisualizer::Storing { step });
            });
        }
        ToVisualizer::Remove { name } => wasm_bindgen_futures::spawn_local(async move {
            if let Ok(dir) = store_dir(false).await {
                let _ = JsFuture::from(dir.remove_entry(&name)).await;
            }
        }),
    }
}

/// Take the audio the audio worker sends: `{t: "pcm", data, rate, latency}` (interleaved
/// stereo, and milliseconds until its end is heard) and `{t: "flush"}` when it was dropped.
fn listen_to_audio(port: MessagePort) {
    let on_audio = Closure::<dyn FnMut(MessageEvent)>::new(|e: MessageEvent| {
        let d = e.data();
        let get = |k: &str| Reflect::get(&d, &k.into()).ok();
        let kind = get("t").and_then(|t| t.as_string()).unwrap_or_default();
        with_state(|s| match kind.as_str() {
            "pcm" => {
                let Some(data) = get("data").and_then(|v| v.dyn_into::<Float32Array>().ok()) else {
                    return;
                };
                let num = |k: &str| get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
                let spec = OutputSpec {
                    sample_rate: num("rate") as u32,
                    channels: 2,
                };
                if spec.sample_rate == 0 {
                    return;
                }
                if s.spec != Some(spec) {
                    s.spec = Some(spec);
                    s.scope.set_format(spec);
                }
                s.vis.set_latency(num("latency").max(0.0) as u32);
                s.scope.feed(&data.to_vec());
            }
            "flush" => s.vis.flush(),
            _ => {}
        });
    });
    port.set_onmessage(Some(on_audio.as_ref().unchecked_ref()));
    port.start();
    with_state(|s| s._audio = Some((port, on_audio)));
}

/// Ask for the next frame while the page shows the canvas.
fn schedule() {
    let go = with_state(|s| {
        let go = s.visible && !s.scheduled;
        s.scheduled |= go;
        go
    });
    if go == Some(true) {
        FRAME.with(|f| {
            if let Some(cb) = f.borrow().as_ref() {
                let _ = scope().request_animation_frame(cb.as_ref().unchecked_ref());
            }
        });
    }
}

fn frame() {
    let vis = with_state(|s| {
        s.scheduled = false;
        s.visible.then(|| Rc::clone(&s.vis))
    })
    .flatten();
    if let Some(vis) = vis {
        vis.frame();
        report();
        schedule();
    }
}

/// Tell the page about a new preset, holding or error.
fn report() {
    let changed = with_state(|s| {
        let now = (s.vis.current_preset(), s.vis.held(), s.vis.error());
        (now != s.reported).then(|| {
            s.reported = now.clone();
            now
        })
    })
    .flatten();
    if let Some((current, held, error)) = changed {
        post(&FromVisualizer::State {
            current,
            held,
            error,
        });
    }
}

/// The archives of `sources`, and the names of those that could not be read.
async fn open_all(sources: &[Source]) -> (Vec<Arc<Archive>>, Vec<String>) {
    let mut archives = Vec::new();
    let mut failed = Vec::new();
    for source in sources {
        let (name, data) = match source {
            Source::Url { url } => (url, fetch(url).await),
            Source::Stored { name } => (name, stored(name).await),
        };
        match data.and_then(Archive::open) {
            Ok(a) => archives.push(Arc::new(a)),
            Err(e) => {
                web_sys::console::warn_1(&format!("presets {name}: {e}").into());
                failed.push(name.clone());
            }
        }
    }
    (archives, failed)
}

async fn fetch(url: &str) -> Result<Box<dyn ReadAt>, String> {
    let resp: Response = JsFuture::from(scope().fetch_with_str(url))
        .await
        .map_err(js_err)?
        .dyn_into()
        .map_err(js_err)?;
    if !resp.ok() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let buf = JsFuture::from(resp.array_buffer().map_err(js_err)?)
        .await
        .map_err(js_err)?;
    let bytes = Uint8Array::new(&buf);
    if bytes.length() as usize > MAX_FETCHED {
        return Err("too large".into());
    }
    Ok(Box::new(bytes.to_vec()))
}

/// The directory in the browser's storage that holds the archives.
pub(crate) async fn store_dir(create: bool) -> Result<FileSystemDirectoryHandle, String> {
    let root: FileSystemDirectoryHandle =
        JsFuture::from(scope().navigator().storage().get_directory())
            .await
            .map_err(js_err)?
            .unchecked_into();
    let opts = web_sys::FileSystemGetDirectoryOptions::new();
    opts.set_create(create);
    Ok(
        JsFuture::from(root.get_directory_handle_with_options(STORE_DIR, &opts))
            .await
            .map_err(js_err)?
            .unchecked_into(),
    )
}

async fn file_handle(
    dir: &FileSystemDirectoryHandle,
    name: &str,
    create: bool,
) -> Result<FileSystemFileHandle, String> {
    let opts = web_sys::FileSystemGetFileOptions::new();
    opts.set_create(create);
    Ok(
        JsFuture::from(dir.get_file_handle_with_options(name, &opts))
            .await
            .map_err(js_err)?
            .unchecked_into(),
    )
}

/// The file behind `handle`, read synchronously (a worker may).
async fn file_bytes(handle: &FileSystemFileHandle) -> Result<FileBytes, String> {
    let file: File = JsFuture::from(handle.get_file())
        .await
        .map_err(js_err)?
        .unchecked_into();
    FileBytes::new(file)
}

/// An archive kept in the browser's storage.
async fn stored(name: &str) -> Result<Box<dyn ReadAt>, String> {
    let dir = store_dir(false).await?;
    let handle = file_handle(&dir, name, false).await?;
    Ok(Box::new(file_bytes(&handle).await?))
}

/// A file of the browser's storage being written, closed when dropped.
struct Writer {
    access: web_sys::FileSystemSyncAccessHandle,
    at: u64,
}

impl Writer {
    async fn new(handle: &FileSystemFileHandle) -> Result<Self, String> {
        let access: web_sys::FileSystemSyncAccessHandle =
            JsFuture::from(handle.create_sync_access_handle())
                .await
                .map_err(js_err)?
                .unchecked_into();
        access.truncate_with_f64(0.0).map_err(js_err)?;
        Ok(Self { access, at: 0 })
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        let opts = web_sys::FileSystemReadWriteOptions::new();
        opts.set_at(self.at as f64);
        let n = self
            .access
            .write_with_u8_array_and_options(bytes, &opts)
            .map_err(js_err)?;
        if n as usize != bytes.len() {
            return Err("the browser's storage is full".into());
        }
        self.at += bytes.len() as u64;
        Ok(())
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        let _ = self.access.flush();
        self.access.close();
    }
}

/// Download the full collection into the browser's storage and check it; its presets.
async fn install(url: &str, version: u32, sha256: &str, bytes: u64) -> Result<usize, String> {
    let name = bundle_file(version);
    let dir = store_dir(true).await?;
    let result = async {
        let handle = file_handle(&dir, &name, true).await?;
        download(&handle, url, sha256, bytes).await?;
        post(&FromVisualizer::Storing {
            step: Storing::Checking,
        });
        let archive = Arc::new(Archive::open(Box::new(file_bytes(&handle).await?))?);
        check(&archive, Some(version))
    }
    .await;
    if result.is_err() {
        let _ = JsFuture::from(dir.remove_entry(&name)).await;
    }
    result
}

/// Stream `url` into the file of `handle`: exactly `bytes` with SHA-256 `sha256`.
async fn download(
    handle: &FileSystemFileHandle,
    url: &str,
    sha256: &str,
    bytes: u64,
) -> Result<(), String> {
    let resp: Response = JsFuture::from(scope().fetch_with_str(url))
        .await
        .map_err(js_err)?
        .dyn_into()
        .map_err(js_err)?;
    if !resp.ok() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let reader: web_sys::ReadableStreamDefaultReader = resp
        .body()
        .ok_or("no response body")?
        .get_reader()
        .unchecked_into();
    let mut out = Writer::new(handle).await?;
    let mut hash = sha2::Sha256::new();
    let mut reported = 0;
    loop {
        let chunk = JsFuture::from(reader.read()).await.map_err(js_err)?;
        if Reflect::get(&chunk, &"done".into()).is_ok_and(|d| d.is_truthy()) {
            break;
        }
        let value: Uint8Array = Reflect::get(&chunk, &"value".into())
            .map_err(js_err)?
            .dyn_into()
            .map_err(js_err)?;
        let part = value.to_vec();
        if out.at + part.len() as u64 > bytes {
            return Err("the collection is larger than its index says".into());
        }
        hash.update(&part);
        out.write(&part)?;
        if out.at - reported >= 1 << 20 {
            reported = out.at;
            post(&FromVisualizer::Storing {
                step: Storing::Loading {
                    done: out.at,
                    of: bytes,
                },
            });
        }
    }
    if out.at != bytes || hex(hash) != sha256 {
        return Err("the collection does not match its index".into());
    }
    Ok(())
}

/// Keep the archive `file` the user picked, if it holds presets: its name in the storage and
/// its presets.
async fn import(file: File) -> Result<(String, usize), String> {
    if file.size() as u64 > MAX_ARCHIVE {
        return Err("the archive is too large".into());
    }
    let source = FileBytes::new(file.clone())?;
    let archive = Arc::new(Archive::open(Box::new(FileBytes::new(file)?))?);
    post(&FromVisualizer::Storing {
        step: Storing::Checking,
    });
    let presets = check(&archive, None)?;
    let stored = format!("own-{:x}.zip", js_sys::Date::now() as u64);
    let dir = store_dir(true).await?;
    let copied = async {
        let handle = file_handle(&dir, &stored, true).await?;
        let mut out = Writer::new(&handle).await?;
        let mut buf = vec![0; 1 << 20];
        while out.at < source.size() {
            let n = (source.size() - out.at).min(buf.len() as u64) as usize;
            source.read_at(out.at, &mut buf[..n])?;
            out.write(&buf[..n])?;
        }
        Ok::<_, String>(())
    }
    .await;
    if let Err(e) = copied {
        let _ = JsFuture::from(dir.remove_entry(&stored)).await;
        return Err(e);
    }
    Ok((stored, presets))
}

/// A browser `File`, read at any offset.
struct FileBytes {
    file: File,
    reader: FileReaderSync,
}

impl FileBytes {
    fn new(file: File) -> Result<Self, String> {
        Ok(Self {
            file,
            reader: FileReaderSync::new().map_err(js_err)?,
        })
    }
}

impl ReadAt for FileBytes {
    fn size(&self) -> u64 {
        self.file.size() as u64
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), String> {
        let end = offset + buf.len() as u64;
        let blob: Blob = self
            .file
            .slice_with_f64_and_f64(offset as f64, end as f64)
            .map_err(js_err)?;
        let read = self.reader.read_as_array_buffer(&blob).map_err(js_err)?;
        let bytes = Uint8Array::new(&read);
        if bytes.length() as usize != buf.len() {
            return Err("read past the end of the archive".into());
        }
        bytes.copy_to(buf);
        Ok(())
    }
}

/// The two colours of the cover at `url`, from a small copy the browser decodes.
async fn cover(url: &str) -> Result<([u8; 3], [u8; 3]), String> {
    let resp: Response = JsFuture::from(scope().fetch_with_str(url))
        .await
        .map_err(js_err)?
        .dyn_into()
        .map_err(js_err)?;
    if !resp.ok() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let blob: Blob = JsFuture::from(resp.blob().map_err(js_err)?)
        .await
        .map_err(js_err)?
        .unchecked_into();
    let bitmap: web_sys::ImageBitmap = JsFuture::from(
        scope()
            .create_image_bitmap_with_blob(&blob)
            .map_err(js_err)?,
    )
    .await
    .map_err(js_err)?
    .unchecked_into();
    let canvas = OffscreenCanvas::new(COVER_SIDE, COVER_SIDE).map_err(js_err)?;
    let ctx: web_sys::OffscreenCanvasRenderingContext2d = canvas
        .get_context("2d")
        .map_err(js_err)?
        .ok_or("no 2d context")?
        .unchecked_into();
    let side = f64::from(COVER_SIDE);
    ctx.draw_image_with_image_bitmap_and_dw_and_dh(&bitmap, 0.0, 0.0, side, side)
        .map_err(js_err)?;
    bitmap.close();
    let data = ctx
        .get_image_data(0.0, 0.0, side, side)
        .map_err(js_err)?
        .data();
    Ok(cover_colours(&data))
}
