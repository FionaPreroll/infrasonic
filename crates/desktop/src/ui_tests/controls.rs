// SPDX-License-Identifier: GPL-3.0-only
//! Every control of a page clicked, as `clicks` lists the pages. The controls are found as a screen reader finds them
//! and clicked with the pointer where they are, so that a control added to a page is tested without a line here. A
//! click has to do something: change what the window shows, what plays, the configuration or the files, ask the
//! server to change something, or reach the system (a dialog, the browser), which the test takes the place of.
//! A page that says which songs it is about has only those played.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use i_slint_backend_testing::{AccessibleRole as Role, ElementHandle, ElementQuery};
use infrasonic_core::engine::{Command, PlayState};
use infrasonic_core::local::LocalLibrary;
use infrasonic_subsonic as ss;
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, PhysicalSize, SharedString};
use wiremock::MockServer;

use super::{Fixture, stub};
use crate::desktop::{Desktop, select_language};
use crate::ui::*;

/// So high that no page has to be scrolled.
const TALL: (u32, u32) = (1280, 2400);
/// How long a click may take to show what it did.
const PATIENCE: Duration = Duration::from_secs(5);

type Open = Box<dyn Fn(&App, &RefCell<Desktop>)>;
type SongIds = Box<dyn Fn(&LocalLibrary) -> Vec<String>>;

/// A page, a menu or a dialog whose controls are clicked.
pub(super) struct Scene {
    name: &'static str,
    /// The component in `ui/` that holds the controls.
    pub(super) component: &'static str,
    /// Shows the page, whatever was open before.
    page: Open,
    /// Opens what is over the page: a menu, a dialog.
    over: Option<Open>,
    /// What to do there next, once that control is there.
    then: Option<(&'static str, Open)>,
    /// The button that opens the scene as a list or menu of its own window.
    popup: Option<&'static str>,
    /// A control that is there once the page has all it asked for.
    ready: &'static str,
    /// The songs the page is about, by their ids.
    songs: Option<SongIds>,
    /// Controls that lead where one is already.
    here: &'static [&'static str],
    /// Controls that do what they do as the pointer comes, before a click.
    on_hover: &'static [&'static str],
    size: (u32, u32),
    /// Only the controls for which this is true.
    only: fn(&Control) -> bool,
}

impl Scene {
    pub(super) fn new(
        name: &'static str,
        component: &'static str,
        ready: &'static str,
        page: impl Fn(&App, &RefCell<Desktop>) + 'static,
    ) -> Self {
        Self {
            name,
            component,
            page: Box::new(page),
            over: None,
            then: None,
            popup: None,
            ready,
            songs: None,
            here: &[],
            on_hover: &[],
            size: TALL,
            // The letters beside a list jump only where the list scrolls.
            only: |c| !c.is_letter(),
        }
    }

    pub(super) fn over(mut self, open: impl Fn(&App, &RefCell<Desktop>) + 'static) -> Self {
        self.over = Some(Box::new(open));
        self
    }

    pub(super) fn then(
        mut self,
        ready: &'static str,
        then: impl Fn(&App, &RefCell<Desktop>) + 'static,
    ) -> Self {
        self.then = Some((ready, Box::new(then)));
        self
    }

    pub(super) fn songs(mut self, songs: impl Fn(&LocalLibrary) -> Vec<String> + 'static) -> Self {
        self.songs = Some(Box::new(songs));
        self
    }

    pub(super) fn here(mut self, here: &'static [&'static str]) -> Self {
        self.here = here;
        self
    }

    pub(super) fn on_hover(mut self, on_hover: &'static [&'static str]) -> Self {
        self.on_hover = on_hover;
        self
    }

    pub(super) fn popup(mut self, button: &'static str) -> Self {
        self.popup = Some(button);
        self
    }

    pub(super) fn size(mut self, width: u32, height: u32) -> Self {
        self.size = (width, height);
        self
    }

    pub(super) fn only(mut self, only: fn(&Control) -> bool) -> Self {
        self.only = only;
        self
    }
}

/// A control as a screen reader has it, and where it is.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Control {
    pub(super) role: Role,
    pub(super) label: String,
    /// The component it is, if it is one.
    pub(super) kind: String,
    pub(super) x: f32,
    pub(super) y: f32,
    width: f32,
    height: f32,
    /// Chosen already, so that a click on it changes nothing.
    chosen: bool,
}

impl Control {
    /// A letter of the bar beside a long list.
    pub(super) fn is_letter(&self) -> bool {
        self.kind == "Rectangle" && self.label.chars().count() == 1
    }

    fn of(e: &ElementHandle) -> Option<Self> {
        let is_control = matches!(
            e.accessible_role()?,
            Role::Button
                | Role::Checkbox
                | Role::Combobox
                | Role::RadioButton
                | Role::Slider
                | Role::Switch
                | Role::Tab
                | Role::ListItem
                | Role::TextInput
        );
        (is_control && e.accessible_enabled() != Some(false)).then(|| Self::any(e))?
    }

    /// What `e` is, a control or not.
    fn any(e: &ElementHandle) -> Option<Self> {
        let role = e.accessible_role()?;
        let (at, size) = (e.absolute_position(), e.size());
        Some(Self {
            role,
            label: e.accessible_label().unwrap_or_default().into(),
            kind: e.type_name().unwrap_or_default().into(),
            x: at.x,
            y: at.y,
            width: size.width,
            height: size.height,
            chosen: e.accessible_item_selected() == Some(true)
                || (role == Role::RadioButton && e.accessible_checked() == Some(true)),
        })
    }

    fn holds(&self, other: &Self) -> bool {
        let at = other.middle();
        (self.x..self.x + self.width).contains(&at.x)
            && (self.y..self.y + self.height).contains(&at.y)
    }

    fn middle(&self) -> LogicalPosition {
        LogicalPosition::new(self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    /// The place `part` of the way along a slider, which may stand.
    fn along(&self, part: f32) -> LogicalPosition {
        let middle = self.middle();
        if self.height > self.width {
            LogicalPosition::new(middle.x, self.y + self.height * part)
        } else {
            LogicalPosition::new(self.x + self.width * part, middle.y)
        }
    }

    /// The same control in the page opened again. The rows of a list count as one.
    fn is(&self, other: &Self) -> bool {
        self.role == other.role
            && self.kind == other.kind
            && (self.x - other.x).abs() < 2.0
            && (self.role == Role::ListItem
                || (self.label == other.label && (self.y - other.y).abs() < 2.0))
    }
}

/// What the player shows and does, to see what a click changed.
#[derive(Debug, Clone, PartialEq)]
struct State {
    shown: Vec<String>,
    queue: Vec<String>,
    current: Option<usize>,
    play: PlayState,
    position: f64,
    volume: u8,
    repeat: String,
    /// The configuration, and what is kept of the visualizer's presets.
    kept: [String; 2],
}

pub(super) struct Clicker<'a> {
    fx: &'a mut Fixture,
    server: Option<&'a MockServer>,
    /// How often a click reached the system.
    system: Rc<Cell<usize>>,
    /// The songs in the queue before a click.
    others: Vec<ss::Child>,
    clicked: usize,
    problems: Vec<String>,
}

impl<'a> Clicker<'a> {
    pub(super) fn new(fx: &'a mut Fixture, server: Option<&'a MockServer>) -> Self {
        let system = Rc::new(Cell::new(0));
        stand_in_for_the_system(&fx.ui, &system);
        let others = super::album_named(&fx.library, "Sine Studies").song;
        Self {
            fx,
            server,
            system,
            others,
            clicked: 0,
            problems: Vec::new(),
        }
    }

    /// Click every control of `scenes`, one after the other, each in its page opened anew.
    pub(super) fn click_all(mut self, scenes: &[Scene]) {
        for scene in scenes {
            let controls = self.controls_with_hover(scene).unwrap_or_else(|problem| {
                self.problems.push(format!("{}: {problem}", scene.name));
                Vec::new()
            });
            for (row, control) in controls {
                self.clicked += 1;
                if let Err(problem) = self.click(scene, row.as_ref(), &control) {
                    self.problems.push(format!(
                        "{}: {:?} \"{}\" ({}) {problem}",
                        scene.name, control.role, control.label, control.kind
                    ));
                }
            }
        }
        assert!(
            self.problems.is_empty(),
            "{} of {} controls:\n{}",
            self.problems.len(),
            self.clicked,
            self.problems.join("\n")
        );
    }

    /// The scene's controls, and those that show only while the pointer is over another, with that one.
    fn controls_with_hover(
        &mut self,
        scene: &Scene,
    ) -> Result<Vec<(Option<Control>, Control)>, String> {
        self.open(scene)?;
        let there = self.controls(scene);
        let mut all: Vec<(Option<Control>, Control)> = Vec::new();
        for c in there.iter().filter(|c| (scene.only)(c)) {
            if !all.iter().any(|(_, a)| a.is(c)) {
                all.push((None, c.clone()));
            }
        }
        // Over the controls, and over the texts beside them, whose line may be one to point at.
        let mut rows: Vec<Control> = all.iter().map(|(_, c)| c.clone()).collect();
        let texts: Vec<Control> = self
            .handles(scene)
            .iter()
            .filter_map(Control::any)
            .collect();
        rows.extend(
            texts
                .into_iter()
                .filter(|t| !there.iter().any(|c| c.holds(t))),
        );
        for row in rows.iter().filter(|_| scene.popup.is_none()) {
            self.point(row.middle());
            for c in self.controls(scene) {
                let known = there.iter().chain(all.iter().map(|(_, a)| a)).any(|a| {
                    a.is(&c) || (a.role, &a.label, &a.kind) == (c.role, &c.label, &c.kind)
                });
                if !known && (scene.only)(&c) {
                    all.push((Some(row.clone()), c));
                }
            }
        }
        all.retain(|(_, c)| {
            (!c.chosen || c.role == Role::ListItem) && !scene.here.contains(&c.label.as_str())
        });
        if all.is_empty() {
            return Err("no controls".into());
        }
        Ok(all)
    }

    fn controls(&self, scene: &Scene) -> Vec<Control> {
        self.handles(scene).iter().filter_map(Control::of).collect()
    }

    fn handles(&self, scene: &Scene) -> Vec<ElementHandle> {
        let all = ElementQuery::from_root(&self.fx.ui);
        let in_scene = if scene.component == "App" {
            all
        } else {
            all.match_inherits(scene.component).match_descendants()
        };
        in_scene.find_all()
    }

    /// Click `control` (over `row`, where it shows only then) and see that it did something.
    fn click(
        &mut self,
        scene: &Scene,
        row: Option<&Control>,
        control: &Control,
    ) -> Result<(), String> {
        let closed = self.open(scene)?;
        if let Some(row) = row {
            self.point(row.middle());
        }
        // Its name may say what it does next (Remove from favorites), so its place counts too.
        let now = self.controls(scene);
        let control = now
            .iter()
            .find(|c| c.is(control))
            .or_else(|| {
                let alike = |c: &&Control| c.role == control.role && c.kind == control.kind;
                let mut alikes = now.iter().filter(alike);
                (alikes.clone())
                    .find(|c| (c.x, c.y) == (control.x, control.y))
                    .or_else(|| alikes.find(|c| c.label == control.label))
            })
            .cloned()
            .ok_or("is gone when the page is opened again")?;
        let mut before = self.state();
        let asked = self.asked();
        if scene.popup.is_some() {
            self.act(scene, &control);
        } else {
            self.point(control.middle());
            if !self.controls(scene).iter().any(|c| c.is(&control)) {
                return Err("goes away under the pointer".into());
            }
            if !scene.on_hover.contains(&control.label.as_str()) {
                before = self.state();
            }
            match control.role {
                Role::Slider => self.drag(control.along(0.25), control.along(0.75)),
                _ => self.press(control.middle()),
            }
        }
        match control.role {
            Role::TextInput => self.key("x".into()),
            Role::Combobox => self.choose(scene, &now)?,
            // A list's song or row is picked with a click and played or opened with two.
            Role::ListItem if scene.popup.is_none() => {
                self.pump(0);
                self.press(control.middle());
            }
            _ => {}
        }
        // What is there only to take away what is open or shown.
        let closing = [
            "Cancel",
            "Close",
            "Servers",
            "Leave full screen",
            "Presets",
            "Try again",
        ];
        let closes = closing.contains(&control.label.as_str());
        let deadline = Instant::now() + PATIENCE;
        let after = loop {
            // At once too: what it does may be over soon.
            let after = self.state();
            // A menu that only closes did nothing.
            let changed = after != before && (closes || closed.as_ref() != Some(&after));
            if changed || self.asked() != asked {
                break after;
            }
            if Instant::now() > deadline {
                return Err("does nothing".into());
            }
            self.pump(3);
        };
        self.check_songs(scene, &control, &before, after)
    }

    /// A click that played something played the page's songs, all of them if it says so.
    fn check_songs(
        &mut self,
        scene: &Scene,
        control: &Control,
        before: &State,
        mut after: State,
    ) -> Result<(), String> {
        let Some(songs) = &scene.songs else {
            return Ok(());
        };
        let label = control.label.as_str();
        let shuffles = label.starts_with("Shuffle");
        let plays = shuffles
            || label == "Play"
            || label.starts_with("Play ") && label != "Play next"
            || ["SongItem", "PlaylistSong"].contains(&control.kind.as_str());
        let deadline = Instant::now() + PATIENCE;
        while plays && after.play != PlayState::Playing {
            if Instant::now() > deadline {
                return Err(format!("plays nothing ({:?})", after.play));
            }
            self.pump(3);
            after = self.state();
        }
        let mut of_page: BTreeSet<String> = songs(&self.fx.library).into_iter().collect();
        // An album's tile plays or queues the whole album.
        if ["Rectangle", "CoverButton"].contains(&control.kind.as_str()) {
            let whole = of_page.iter().flat_map(|id| album_of(&self.fx.library, id));
            of_page = whole.collect();
        }
        let known: BTreeSet<&String> = before.queue.iter().collect();
        let new: BTreeSet<String> = (after.queue.iter())
            .filter(|id| plays || !known.contains(id))
            .cloned()
            .collect();
        if let Some(id) = new.iter().find(|id| !of_page.contains(*id)) {
            return Err(format!("plays {id}, which is not of this page"));
        }
        if shuffles && new != of_page {
            return Err(format!(
                "plays {} of the page's {} songs",
                new.len(),
                of_page.len()
            ));
        }
        Ok(())
    }

    /// Choose in the list a box opened, one that is not chosen yet.
    fn choose(&mut self, scene: &Scene, before: &[Control]) -> Result<(), String> {
        self.pump(3);
        let choices: Vec<Control> = (self.controls(scene).into_iter())
            .filter(|c| !before.contains(c))
            .collect();
        let other = choices.iter().find(|c| !c.chosen);
        if let Some(choice) = other.or(choices.first()) {
            self.act(scene, choice);
            return Ok(());
        }
        Err("opens no list".into())
    }

    /// Do what a click on `control` does, as a screen reader asks for it: a list or menu is a window of its own,
    /// whose place is not told.
    fn act(&self, scene: &Scene, control: &Control) {
        let handles = self.handles(scene);
        if let Some(e) = handles
            .iter()
            .find(|e| Control::of(e).as_ref() == Some(control))
        {
            e.invoke_accessible_default_action();
        }
    }

    /// Show the scene, with nothing else open and the same songs in the queue. For what is over a page, what the page
    /// is without it.
    fn open(&mut self, scene: &Scene) -> Result<Option<State>, String> {
        let ui = self.fx.ui.clone_strong();
        // Tags being written close the editor once they are, also one opened since.
        while ui.global::<Tags>().get_saving() {
            self.pump(1);
        }
        let size = PhysicalSize::new(scene.size.0, scene.size.1);
        self.fx.screen.window.set_size(size);
        ui.window().dispatch_event(WindowEvent::PointerExited);
        // Closes a list still open.
        self.key(slint::platform::Key::Escape.into());
        close_all(&ui);
        // Each page is made anew.
        ui.global::<Library>().set_view(View::More);
        self.rewind();
        (scene.page)(&ui, &self.fx.screen.desktop);
        let closed = scene.over.as_ref().map(|over| {
            self.settle();
            let closed = self.state();
            over(&ui, &self.fx.screen.desktop);
            closed
        });
        if let Some(button) = scene.popup {
            self.settle();
            let closed = self.state();
            self.wait_for(scene, button)?;
            if let Some(button) = self.controls(scene).iter().find(|c| c.label == button) {
                self.act(scene, button);
            }
            self.wait_for(scene, scene.ready)?;
            return Ok(Some(closed));
        }
        if let Some((ready, then)) = &scene.then {
            self.wait_for(scene, ready)?;
            then(&ui, &self.fx.screen.desktop);
        }
        self.wait_for(scene, scene.ready)?;
        self.settle();
        Ok(closed)
    }

    /// Until the scene has the control `label`.
    fn wait_for(&mut self, scene: &Scene, label: &str) -> Result<(), String> {
        let deadline = Instant::now() + 3 * PATIENCE;
        loop {
            let there = self.controls(scene);
            if there.iter().any(|c| c.label == label || label.is_empty()) {
                return Ok(());
            }
            if Instant::now() > deadline {
                let there: Vec<_> = there.iter().map(|c| (&c.role, &c.label)).collect();
                return Err(format!("no \"{label}\" among {there:?}"));
            }
            self.pump(3);
        }
    }

    /// Songs that are on no page of the tests' in the queue, paused at the second.
    fn rewind(&mut self) {
        let ids: Vec<String> = self.others.iter().map(|s| s.id.clone()).collect();
        // Again where a server just chosen makes a new session, which begins with an empty queue.
        for _ in 0..30 {
            let tracks = self
                .others
                .iter()
                .map(infrasonic_core::track_from_child)
                .collect();
            {
                let d = self.fx.screen.desktop.borrow();
                d.send(Command::SetRepeat(infrasonic_core::engine::RepeatMode::Off));
                d.send(Command::SetVolume(80));
                d.send(Command::SetQueue {
                    tracks,
                    start: 1,
                    position: 1.0,
                    play: false,
                });
            }
            let deadline = Instant::now() + Duration::from_secs(1);
            while Instant::now() < deadline {
                self.pump(1);
                let s = self.state();
                if s.queue == ids
                    && s.current == Some(1)
                    && s.play != PlayState::Playing
                    && s.volume == 80
                {
                    return;
                }
            }
        }
        panic!("the queue is not set: {:?}", self.state());
    }

    fn state(&self) -> State {
        let s = self.fx.screen.desktop.borrow().snapshot();
        let shown = ElementQuery::from_root(&self.fx.ui).find_all();
        State {
            shown: shown
                .iter()
                .filter_map(|e| {
                    let role = e.accessible_role()?;
                    let at = e.absolute_position();
                    Some(format!(
                        "{role:?} {:?} {:?} {:?} {:?} {:?} {:.0},{:.0}",
                        e.accessible_label(),
                        e.accessible_value(),
                        e.accessible_checked(),
                        e.accessible_item_selected(),
                        e.accessible_expanded(),
                        at.x,
                        at.y
                    ))
                })
                .collect(),
            queue: s.queue.iter().map(|e| e.track.id.clone()).collect(),
            current: s.current_index,
            play: s.state,
            position: s.position,
            volume: s.volume,
            repeat: format!("{:?}", s.repeat),
            kept: [
                &self.fx.config_path,
                &self.fx.dir.path().join("data/visualizer/presets.json"),
            ]
            .map(|file| std::fs::read_to_string(file).unwrap_or_default()),
        }
    }

    /// What was asked of the server that changes something there or tries a failed download again, and of the system.
    fn asked(&self) -> usize {
        let of_server = self.server.map_or(0, |server| {
            let requests = self
                .fx
                .rt
                .block_on(server.received_requests())
                .unwrap_or_default();
            requests
                .iter()
                .filter(|r| {
                    let endpoint = r.url.path().rsplit('/').next().unwrap_or_default();
                    // A download that fails at once may be over before the window shows it.
                    let gone = || {
                        r.url
                            .query_pairs()
                            .any(|(k, v)| k == "id" && v == stub::GONE)
                    };
                    if ["stream", "download"].contains(&endpoint) && gone() {
                        return true;
                    }
                    [
                        "create",
                        "update",
                        "delete",
                        "star",
                        "unstar",
                        "setRating",
                        "startScan",
                        "refresh",
                        "download",
                    ]
                    .iter()
                    .any(|change| endpoint.starts_with(change) && endpoint != "download")
                })
                .count()
        });
        of_server + self.system.get()
    }

    fn point(&mut self, position: LogicalPosition) {
        self.fx
            .ui
            .window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        self.pump(1);
    }

    fn press(&mut self, position: LogicalPosition) {
        self.drag(position, position);
    }

    fn drag(&mut self, from: LogicalPosition, to: LogicalPosition) {
        let button = PointerEventButton::Left;
        let window = self.fx.ui.window();
        window.dispatch_event(WindowEvent::PointerMoved { position: from });
        window.dispatch_event(WindowEvent::PointerPressed {
            position: from,
            button,
        });
        window.dispatch_event(WindowEvent::PointerMoved { position: to });
        window.dispatch_event(WindowEvent::PointerReleased {
            position: to,
            button,
        });
    }

    fn key(&mut self, text: SharedString) {
        let window = self.fx.ui.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
    }

    /// Handle what came and let the window follow the engine; `rounds` times with a while in between.
    fn pump(&mut self, rounds: usize) {
        let screen = &mut self.fx.screen;
        for round in 0..=rounds {
            if round > 0 {
                std::thread::sleep(Duration::from_millis(5));
                screen
                    .clock
                    .set(screen.clock.get() + Duration::from_millis(60));
            }
            while let Ok(msg) = screen.from.try_recv() {
                screen.desktop.borrow_mut().handle(msg);
            }
            screen.desktop.borrow_mut().tick();
            slint::platform::update_timers_and_animations();
        }
    }

    /// Until nothing changes any more.
    fn settle(&mut self) {
        let deadline = Instant::now() + 6 * PATIENCE;
        // Longer than a double click may take.
        let clock = &self.fx.screen.clock;
        clock.set(clock.get() + Duration::from_secs(1));
        let mut last = self.state();
        loop {
            self.pump(4);
            let now = self.state();
            if now == last {
                return;
            }
            assert!(Instant::now() < deadline, "the window does not settle");
            last = now;
        }
    }
}

/// The songs of the album the song `id` is on, by the ids of where it is from.
fn album_of(library: &LocalLibrary, id: &str) -> Vec<String> {
    let local = infrasonic_core::is_local(id);
    let song = library
        .song(&stub::ours(id))
        .expect("a song of the test music");
    let album = library
        .album(&song.album_id.expect("its album"))
        .expect("an album");
    let ids = album.song.into_iter().map(|s| s.id);
    ids.map(|id| if local { id } else { stub::theirs(&id) })
        .collect()
}

/// Close every menu, dialog, note and panel.
fn close_all(ui: &App) {
    ui.global::<Songs>().set_menu(false);
    ui.global::<Columns>().set_menu(false);
    ui.global::<Vis>().set_menu(false);
    ui.global::<Vis>().set_list_menu(false);
    ui.global::<Vis>().set_note(false);
    ui.global::<Vis>().set_query("".into());
    ui.global::<Comfort>().set_menu(false);
    ui.global::<Comfort>().set_sub(0);
    ui.global::<Folders>().set_menu(false);
    ui.global::<Podcasts>().set_menu(false);
    if ui.global::<Tags>().get_open() {
        ui.global::<Tags>().invoke_cancel();
    }
    ui.global::<Tags>().set_saved(0);
    ui.global::<Shares>().set_copied("".into());
    ui.global::<Shares>().set_failed(false);
    ui.global::<Shares>().set_editing("".into());
    ui.global::<Radio>().set_form(false);
    ui.global::<Player>().set_unplayable_count(0);
    ui.global::<Player>().set_visualizer(false);
    ui.global::<Queue>().set_panel(Panel::Closed);
    ui.global::<Settings>().set_form_open(false);
    ui.global::<Settings>().set_query("".into());
    ui.global::<Settings>().set_group(Group::Playback);
    select_language(infrasonic_core::settings::Language::En);
    let lib = ui.global::<Library>();
    lib.set_ask(Ask::None);
    lib.set_problem(false);
    lib.set_naming(false);
    lib.set_zoom(false);
    lib.set_query("".into());
    ui.set_keys_shown(false);
}

/// Count what would open a dialog of the system or its browser, reach the network or the clipboard, or ask the
/// visualizer's renderer, which there is none of without a GPU.
fn stand_in_for_the_system(ui: &App, system: &Rc<Cell<usize>>) {
    let count = || {
        let system = Rc::clone(system);
        move || system.set(system.get() + 1)
    };
    macro_rules! count {
        ($global:ty: $($on:ident($($arg:ident),*)),+) => {
            $({
                let count = count();
                ui.global::<$global>().$on(move |$($arg),*| {
                    $(let _ = $arg;)*
                    count()
                });
            })+
        };
    }
    count!(Library: on_save_cover(), on_copy_cover());
    count!(Settings: on_add_folder(), on_exclude_folder(), on_open_report_folder(path), on_check_updates(), on_download_update());
    count!(Tags: on_choose_cover());
    count!(Vis: on_pick_collection(zip), on_load_collection(), on_find_screens(), on_previous(), on_next(), on_show(id));
    count!(Radio: on_open_home(id));
    count!(Podcasts: on_copy_feed());
    count!(Shares: on_copy(id));
}
