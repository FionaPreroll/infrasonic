// SPDX-License-Identifier: GPL-3.0-only
//! What winit leaves out of AppKit: the files Finder opens with the player, and a window below the desktop's icons.
//!
//! The files ("Open With", a double click once the player is the default, a file dropped on its Dock icon): macOS
//! starts the app, or keeps the one running, and hands it the files as an Apple event, not as arguments; AppKit passes
//! them on to the application delegate's `application:openURLs:`.
//!
//! Winit has a delegate of its own, without that method, and expects to stay the delegate. So the method is added
//! to winit's delegate class, once winit made it and before the event loop runs.
//!
//! This is the crate's only unsafe code: one call into the Objective-C runtime, and winit's handle read as a view.
#![allow(unsafe_code)]

use std::path::PathBuf;
use std::sync::OnceLock;

use objc2::MainThreadMarker;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{ffi, sel};
use objc2_app_kit::{NSApplication, NSView, NSWindowCollectionBehavior};
use objc2_core_graphics::{CGWindowLevelForKey, CGWindowLevelKey};
use objc2_foundation::{NSArray, NSURL};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::winit::window::Window;

type Open = Box<dyn Fn(Vec<PathBuf>) + Send + Sync>;

/// Where the files go.
static OPEN: OnceLock<Open> = OnceLock::new();

/// `- (void)application:(NSApplication *)application openURLs:(NSArray<NSURL *> *)urls`
extern "C-unwind" fn open_urls(_: &AnyObject, _: Sel, _: &AnyObject, urls: &NSArray<NSURL>) {
    let paths: Vec<PathBuf> = urls.iter().filter_map(|url| url.to_file_path()).collect();
    if let Some(open) = OPEN.get() {
        open(paths);
    }
}

/// Hand the files that macOS opens with the player to `open`. Call it on the main thread after Slint chose its
/// backend (which makes winit's event loop and delegate) and before the event loop runs.
pub fn open_files(open: impl Fn(Vec<PathBuf>) + Send + Sync + 'static) {
    let Some(mtm) = MainThreadMarker::new() else {
        tracing::warn!("Finder's files are not taken: not on the main thread");
        return;
    };
    if OPEN.set(Box::new(open)).is_err() {
        return;
    }
    let app = NSApplication::sharedApplication(mtm);
    let Some(delegate) = app.delegate() else {
        tracing::warn!("Finder's files are not taken: the app has no delegate");
        return;
    };
    let object: &AnyObject = delegate.as_ref();
    let class: &AnyClass = object.class();
    let types = c"v@:@@";
    // SAFETY: `open_urls` has the signature `types` describes, that of `application:openURLs:`; casting it to the
    // runtime's untyped `Imp` is how methods are added. The runtime keeps a method added only where the class has
    // none of that name, which winit's has not.
    let added = unsafe {
        let imp: Imp = std::mem::transmute::<
            extern "C-unwind" fn(&AnyObject, Sel, &AnyObject, &NSArray<NSURL>),
            Imp,
        >(open_urls);
        ffi::class_addMethod(
            std::ptr::from_ref(class).cast_mut(),
            sel!(application:openURLs:),
            imp,
            types.as_ptr(),
        )
    };
    if !added.as_bool() {
        tracing::warn!(
            "Finder's files are not taken: {} has its own",
            class.name().to_string_lossy()
        );
    }
}

/// Show `window` on the desktop, for the live wallpaper: right below the icons and so above the system's wallpaper,
/// on every space, where Mission Control leaves it alone and clicks go through it to the Finder.
pub fn below_icons(window: &Window) -> Result<(), String> {
    let handle = window.window_handle().map_err(|e| e.to_string())?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return Err("not a window of AppKit".into());
    };
    // SAFETY: winit's handle holds its window's view, which lives as long as `window`, and winit gives it only on
    // the main thread.
    let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
    let window = view.window().ok_or("the view has no window")?;
    let icons = CGWindowLevelForKey(CGWindowLevelKey::DesktopIconWindowLevelKey);
    window.setLevel(icons as isize - 1);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    window.setIgnoresMouseEvents(true);
    window.setExcludedFromWindowsMenu(true);
    // Hiding the player leaves its wallpaper.
    window.setCanHide(false);
    window.orderFrontRegardless();
    Ok(())
}
