// SPDX-License-Identifier: GPL-3.0-only
//! The files Finder opens with the player ("Open With", a double click once the player is the default, a file
//! dropped on its Dock icon). macOS starts the app, or keeps the one running, and hands it the files as an Apple
//! event, not as arguments; AppKit passes them on to the application delegate's `application:openURLs:`.
//!
//! Winit has a delegate of its own, without that method, and expects to stay the delegate. So the method is added
//! to winit's delegate class, once winit made it and before the event loop runs. This is the crate's only unsafe
//! code: one call into the Objective-C runtime.
#![allow(unsafe_code)]

use std::path::PathBuf;
use std::sync::OnceLock;

use objc2::MainThreadMarker;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{ffi, sel};
use objc2_app_kit::NSApplication;
use objc2_foundation::{NSArray, NSURL};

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
