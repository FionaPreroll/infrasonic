// SPDX-License-Identifier: GPL-3.0-only
//! What winit leaves out of AppKit: the files Finder opens with the player, its icon in the Dock clicked while it
//! runs, and a window below the desktop's icons.
//!
//! macOS hands an app the files opened with it ("Open With", a double click once the player is the default, a file
//! dropped on its Dock icon) as an Apple event, not as arguments; AppKit passes them on to the application delegate's
//! `application:openURLs:`, and a click on the Dock icon to its `applicationShouldHandleReopen:hasVisibleWindows:`.
//! Winit has a delegate of its own, without those methods, and expects to stay the delegate. So the methods are added
//! to winit's delegate class, once winit made it and before the event loop runs.
//!
//! This is the crate's only unsafe code: calls into the Objective-C runtime.
#![allow(unsafe_code)]

use std::ffi::CStr;
use std::path::PathBuf;
use std::sync::OnceLock;

use objc2::MainThreadMarker;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{ffi, sel};
use objc2_app_kit::{NSApplication, NSView, NSWindowCollectionBehavior};
use objc2_core_graphics::{CGWindowLevelForKey, CGWindowLevelKey};
use objc2_foundation::{NSArray, NSURL};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::winit::window::Window;

type Open = Box<dyn Fn(Vec<PathBuf>) + Send + Sync>;
type Reopen = Box<dyn Fn() + Send + Sync>;

/// Where the files and the clicks go.
static FOLLOW: OnceLock<(Open, Reopen)> = OnceLock::new();

/// `- (void)application:(NSApplication *)application openURLs:(NSArray<NSURL *> *)urls`
extern "C-unwind" fn open_urls(_: &AnyObject, _: Sel, _: &AnyObject, urls: &NSArray<NSURL>) {
    let paths: Vec<PathBuf> = urls.iter().filter_map(|url| url.to_file_path()).collect();
    if let Some((open, _)) = FOLLOW.get() {
        open(paths);
    }
}

/// `- (BOOL)applicationShouldHandleReopen:(NSApplication *)sender hasVisibleWindows:(BOOL)flag`
extern "C-unwind" fn reopen(_: &AnyObject, _: Sel, _: &AnyObject, _: Bool) -> Bool {
    if let Some((_, reopen)) = FOLLOW.get() {
        reopen();
    }
    // AppKit goes on as usual: it brings a minimized window back.
    Bool::YES
}

/// Hand the files that macOS opens with the player to `open`, and call `reopen` when its icon in the Dock is
/// clicked. Call it on the main thread after Slint chose its backend (which makes winit's event loop and delegate) and
/// before the event loop runs.
pub fn follow_app(
    open: impl Fn(Vec<PathBuf>) + Send + Sync + 'static,
    reopened: impl Fn() + Send + Sync + 'static,
) {
    let Some(mtm) = MainThreadMarker::new() else {
        tracing::warn!("Finder and the Dock are not followed: not on the main thread");
        return;
    };
    if FOLLOW.set((Box::new(open), Box::new(reopened))).is_err() {
        return;
    }
    let app = NSApplication::sharedApplication(mtm);
    let Some(delegate) = app.delegate() else {
        tracing::warn!("Finder and the Dock are not followed: the app has no delegate");
        return;
    };
    let object: &AnyObject = delegate.as_ref();
    let class = object.class();
    // SAFETY: each function has the signature its types describe, that of the method it is added as; casting it to
    // the runtime's untyped `Imp` is how methods are added.
    unsafe {
        let open_urls: Imp = std::mem::transmute::<
            extern "C-unwind" fn(&AnyObject, Sel, &AnyObject, &NSArray<NSURL>),
            Imp,
        >(open_urls);
        add(class, sel!(application:openURLs:), open_urls, c"v@:@@");
        let reopen: Imp = std::mem::transmute::<
            extern "C-unwind" fn(&AnyObject, Sel, &AnyObject, Bool) -> Bool,
            Imp,
        >(reopen);
        // BOOL is a C bool on Apple silicon and a signed char on Intel.
        let types = if cfg!(target_arch = "aarch64") {
            c"B@:@B"
        } else {
            c"c@:@c"
        };
        add(
            class,
            sel!(applicationShouldHandleReopen:hasVisibleWindows:),
            reopen,
            types,
        );
    }
}

/// Add a method to `class`.
///
/// # Safety
///
/// `imp` has the signature `types` describes, which is the one of the method `name`.
unsafe fn add(class: &AnyClass, name: Sel, imp: Imp, types: &CStr) {
    // SAFETY: as the caller promises. The runtime keeps a method added only where the class has none of that name.
    let added = unsafe {
        ffi::class_addMethod(
            std::ptr::from_ref(class).cast_mut(),
            name,
            imp,
            types.as_ptr(),
        )
    };
    if !added.as_bool() {
        tracing::warn!("{} has its own {name}", class.name().to_string_lossy());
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
