mod agent;
mod app;
mod captions;
mod document;
mod editor;
mod export;
mod live;
mod locale;
mod math;
mod media;
mod navigator;
mod platform;
mod prediction;
mod research;
mod settings;
mod storage;
mod tabs;
mod ui;
use app::termination;
use editor::{editing, grid, history, viewport};
use math::{equation, formulas, latex};
#[cfg(all(target_os = "macos", not(feature = "portable-pdf")))]
use research::pdf;
use research::{bib, reader};
use storage::{recovery, versions, workspace};
use ui::{icons, ink, library, sidebar};

use document::{Block, blocks};
use gpui::{prelude::*, *};
use gpui_component::{
    Root, TitleBar,
    input::{Input, InputEvent, InputState},
};
use std::{ops::Range, path::PathBuf};
use ui::{TITLE_HEIGHT, button, button_base, styled};
use workspace::Tree;

actions!(
    moyink,
    [
        Save,
        ExportPdf,
        ExportWord,
        ExportTex,
        Assistant,
        AskSelection,
        RewriteSelection,
        Open,
        Toggle,
        Finish,
        Folder,
        Sidebar,
        Quit,
        Preferences,
        CloseNote,
        NextField,
        PrevField,
        Find,
        FindFolder,
        Commands,
        Immersive,
        ParagraphFocus,
        Typewriter,
        EnlargeText,
        ReduceText,
        ResetText,
        QuickOpen,
        Citations,
        ImportDoi,
        Zotero,
        Bibliography,
        BibGB,
        BibIEEE,
        BibAPA,
        EquationRef,
        CaptionRef,
        NoteLinks,
        SplitRight,
        SplitBelow,
        Detach,
        Graph,
        NoteTags,
        NoteTemplates,
        Versions,
        EditTimeline,
        PictureList,
        Proofread,
        Replace,
        FindNext,
        FindPrev,
        Bold,
        Italic,
        Link,
        Outline,
        NewTab,
        PinTab,
        ReopenTab,
        CloseOthers,
        NextTab,
        PrevTab,
        Recent,
        CompleteMath,
        AcceptGhost,
        AcceptPiece,
        PreviousHint,
        NextHint
    ]
);
#[derive(Clone, Copy)]
enum Exit {
    Tab,
    Window,
    App,
}

struct Editor {
    embedded: bool,
    smooth: Option<(Pixels, Pixels)>,
    multi: live::multi::Multi,
    panels: ui::panels::Panels,
    grid_state: grid::GridState,
    #[cfg(not(target_os = "macos"))]
    menu_bar: Entity<gpui_component::menu::AppMenuBar>,
    buffer_id: tabs::split::Buffer,
    split: Option<tabs::split::Split>,
    library: library::Panel,
    nav: navigator::Navigator,
    bib: bib::Library,
    reader: Option<std::rc::Rc<reader::Reader>>,
    prediction: prediction::Engine,
    agent: Option<agent::Agent>,
    initial_model: agent::ModelBadge,
    settings: settings::Settings,
    updates: app::updates::Update,
    formulas: formulas::Book,
    media: media::Media,
    tabs: tabs::Tabs,
    tools: editing::Tools,
    newline: &'static str,
    sheet: ScrollHandle,
    layout_cache: viewport::Layout,
    timing: settings::Timing,
    follow: bool,
    history: history::History,
    span: Option<(usize, usize)>,
    math_cache: math::cache::Cache,
    busy: bool,
    tree: Option<Tree>,
    visible: bool,
    naming: Option<(sidebar::Op, PathBuf, Entity<InputState>)>,
    focus: FocusHandle,
    doc: String,
    blocks: Vec<Block>,
    active: Option<usize>,
    raw: bool,
    path: Option<PathBuf>,
    saved: String,
    entry: Entity<InputState>,
    live: Option<live::Live>,
    message: String,
    dirty: bool,
    pending: bool,
    autosave: recovery::Autosave,
}

fn main() {
    settings::start_clock();
    app::diagnostics::install();
    app::run();
}
