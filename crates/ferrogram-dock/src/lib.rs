//! Reusable declarative **FerroDock** workspace orchestrator for FerroUI + `ferroui-view`.
//!
//! Bridges `ferrodock::controls::DockControl` with reactive `ferroui_view::ComponentHost` panes
//! via a lightweight `IDataTemplate` (`DockPaneLocator`), enabling drag-and-drop docking,
//! horizontal/vertical splitting, pinnable tool edges, multi-tab dynamic documents, floating
//! windows, and one-click workspace presets.

use ferrodock::controls::{DockControl, HostWindow, ManagedHostWindow};
use ferrodock::settings::DockSettings;
use ferrodock_model::controls::*;
use ferrodock_model::core::*;
use ferrodock_model::{FactoryBase, FactoryBaseImpl};
use ferrodock_model_reactiveui::controls::{
    Document, DocumentDock, ProportionalDock, ProportionalDockSplitter, Tool, ToolDock,
};
use ferrodock_model_reactiveui::{impl_factory, Factory, FactoryImpl};
use ferroui_base::data::core::{ValueType, ValueTypes};
use ferroui_base::{BoxedValue, Ref};
use ferroui_controls::templates::{IDataTemplate, ITemplateWithParam};
use ferroui_controls::{Application, Control, TextBlock};
use ferroui_view::{ComponentHost, Element};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

/// Well-known FerroDock tool pane identifiers.
pub const PANE_CHATS: &str = "tool:chats";
pub const PANE_CONTACTS: &str = "tool:contacts";
pub const PANE_SHARED_FILES: &str = "tool:files";
pub const PANE_SEARCH: &str = "tool:search";
pub const PANE_TELEMETRY: &str = "tool:telemetry";
pub const PANE_VOICE_STAGE: &str = "tool:voice";

/// Well-known initial document pane identifiers.
pub const DOC_INITIAL_CHAT: &str = "chat:1001";
pub const DOC_INITIAL_CODE: &str = "code:code-progpu-boot";
pub const DOC_INITIAL_PDF: &str = "pdf:pdf-progpu-arch";
pub const DOC_INITIAL_MARKDOWN: &str = "md:md-progpu-dispatch";

/// Selectable FerroDock workspace arrangements.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WorkspacePreset {
    TelegramClassic,
    DeveloperIde,
    DocumentStudio,
    FocusChat,
}

impl WorkspacePreset {
    pub const ALL: [WorkspacePreset; 4] = [
        Self::TelegramClassic,
        Self::DeveloperIde,
        Self::DocumentStudio,
        Self::FocusChat,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::TelegramClassic => "Telegram Classic",
            Self::DeveloperIde => "Developer IDE",
            Self::DocumentStudio => "PDF & Docs Studio",
            Self::FocusChat => "Focus Mode",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::TelegramClassic => "Telegram",
            Self::DeveloperIde => "Split IDE",
            Self::DocumentStudio => "Docs Studio",
            Self::FocusChat => "Focus",
        }
    }
}

/// Declarative view factory closure: given a FerroDock pane ID, returns a `ferroui_view::Element`.
pub type PaneViewFn = Rc<dyn Fn(&str) -> Element>;

/// `IDataTemplate` resolving any FerroDock `Tool` or `Document` by `IDockable::id()` into a
/// live reactive `ferroui_view::ComponentHost` control.
pub struct DockPaneLocator {
    this: Weak<Self>,
    render_pane: PaneViewFn,
}

impl PartialEq for DockPaneLocator {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl DockPaneLocator {
    pub fn new(render_pane: PaneViewFn) -> Rc<Self> {
        Rc::new_cyclic(|this| Self {
            this: this.clone(),
            render_pane,
        })
    }

    pub fn as_data_template(&self) -> Rc<dyn IDataTemplate> {
        self.this.upgrade().expect("DockPaneLocator is alive")
    }
}

impl ITemplateWithParam<Option<BoxedValue>, Option<Ref<Control>>> for DockPaneLocator {
    fn build(&self, data: &Option<BoxedValue>) -> Option<Ref<Control>> {
        let value = data.as_ref()?;
        let dockable_val = ValueTypes::try_cast(value, ValueType::of::<Rc<dyn IDockable>>())?;
        let dockable = dockable_val.downcast_ref::<Rc<dyn IDockable>>()?;
        let pane_id = dockable.id();
        if pane_id.is_empty() {
            let tb = TextBlock::new();
            tb.set_text(Some("Empty dock pane"));
            return Some(tb.upcast());
        }
        let renderer = self.render_pane.clone();
        let id_owned = pane_id.clone();
        let host = ComponentHost::with_view(move || (renderer)(&id_owned));
        Some(host.upcast())
    }
}

impl IDataTemplate for DockPaneLocator {
    fn match_(&self, data: Option<&BoxedValue>) -> bool {
        let Some(value) = data else {
            return false;
        };
        let Some(cast) = ValueTypes::try_cast(value, ValueType::of::<Rc<dyn IDockable>>()) else {
            return false;
        };
        let Some(dockable) = cast.downcast_ref::<Rc<dyn IDockable>>() else {
            return false;
        };
        // Only match leaf Tool and Document panes, not container docks (RootDock / ProportionalDock).
        dockable.clone().as_document().is_some() || dockable.clone().as_tool().is_some()
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

/// Custom FerroDock `Factory` creating multi-pane Telegram workspace presets and supporting
/// floating windows, pinning, and dynamic tab creation.
pub struct FerroGramDockFactory {
    base: Factory,
    preset: Cell<WorkspacePreset>,
    root_dock: RefCell<Option<Rc<dyn IRootDock>>>,
    primary_docs: RefCell<Option<Rc<dyn IDocumentDock>>>,
    secondary_docs: RefCell<Option<Rc<dyn IDocumentDock>>>,
}

impl FerroGramDockFactory {
    pub fn new(preset: WorkspacePreset) -> Rc<Self> {
        Rc::new_cyclic(|runtime| Self {
            base: Factory::construct(runtime.clone()),
            preset: Cell::new(preset),
            root_dock: RefCell::new(None),
            primary_docs: RefCell::new(None),
            secondary_docs: RefCell::new(None),
        })
    }

    pub fn set_preset(&self, preset: WorkspacePreset) {
        self.preset.set(preset);
    }

    pub fn primary_document_dock(&self) -> Option<Rc<dyn IDocumentDock>> {
        self.primary_docs.borrow().clone()
    }

    pub fn secondary_document_dock(&self) -> Option<Rc<dyn IDocumentDock>> {
        self.secondary_docs.borrow().clone()
    }

    pub fn root_dock(&self) -> Option<Rc<dyn IRootDock>> {
        self.root_dock.borrow().clone()
    }

    fn make_tool(id: &str, title: &str, can_close: bool) -> Rc<dyn IDockable> {
        let tool = Tool::new();
        tool.set_id(id.to_string());
        tool.set_title(title.to_string());
        tool.set_can_close(can_close);
        tool.set_can_pin(true);
        tool.set_can_float(true);
        tool.set_can_drag(true);
        tool.set_can_drop(true);
        tool.set_keep_pinned_dockable_visible(false);
        // Set spacious initial overlay bounds so edge-pinned tools (Search, Shared Files,
        // Telemetry, Voice Stage) never open at FerroDock's 50px minimum sliver.
        match id {
            PANE_VOICE_STAGE => tool.set_pinned_bounds(0.0, 0.0, 960.0, 156.0),
            PANE_CHATS | PANE_CONTACTS => tool.set_pinned_bounds(0.0, 0.0, 320.0, 560.0),
            _ => tool.set_pinned_bounds(0.0, 0.0, 380.0, 560.0),
        }
        tool
    }

    fn make_doc(id: &str, title: &str, can_close: bool) -> Rc<dyn IDockable> {
        let doc = Document::new();
        doc.set_id(id.to_string());
        doc.set_title(title.to_string());
        doc.set_can_close(can_close);
        doc.set_can_float(true);
        doc.set_can_drag(true);
        doc.set_can_drop(true);
        doc
    }
}

impl FactoryBaseImpl for FerroGramDockFactory {
    fn factory_base(&self) -> &FactoryBase {
        self.base.base()
    }
}

impl FactoryImpl for FerroGramDockFactory {
    fn factory(&self) -> &Factory {
        &self.base
    }

    fn create_layout(this: &Self) -> Option<Rc<dyn IRootDock>> {
        let preset = this.preset.get();

        // Reusable tools
        let chats_tool = Self::make_tool(PANE_CHATS, "Chats", false);
        let contacts_tool = Self::make_tool(PANE_CONTACTS, "Contacts", false);
        let files_tool = Self::make_tool(PANE_SHARED_FILES, "Shared Files", false);
        let search_tool = Self::make_tool(PANE_SEARCH, "Global Search", false);
        let telemetry_tool = Self::make_tool(PANE_TELEMETRY, "Telemetry", false);
        let voice_tool = Self::make_tool(PANE_VOICE_STAGE, "Voice Stage", true);

        // Initial rich documents showcasing Chat + FerroText + PDF + Markdown Studio
        let chat_doc = Self::make_doc(DOC_INITIAL_CHAT, "FerroUI Core Dev", false);
        let code_doc = Self::make_doc(DOC_INITIAL_CODE, "FerroText: browser_progpu.rs", true);
        let pdf_doc = Self::make_doc(DOC_INITIAL_PDF, "PDF: ProGPU Architecture", true);
        let md_doc = Self::make_doc(DOC_INITIAL_MARKDOWN, "Markdown Studio", true);

        let left_dock = ToolDock::new();
        left_dock.set_id("LeftTools".to_string());
        left_dock.set_proportion(0.24);
        left_dock.set_alignment(Alignment::Left);
        left_dock.set_active_dockable(Some(chats_tool.clone()));
        left_dock.set_visible_dockables(Some(this.create_list(vec![
            Some(chats_tool.clone()),
            Some(contacts_tool.clone()),
        ])));

        let primary_docs = DocumentDock::new();
        primary_docs.set_id("PrimaryDocuments".to_string());
        primary_docs.set_is_collapsable(false);
        primary_docs.set_can_create_document(false);
        primary_docs.set_enable_window_drag(true);

        let mut secondary_docs_opt: Option<Rc<dyn IDocumentDock>> = None;

        let main_layout = ProportionalDock::new();
        main_layout.set_id("MainLayout".to_string());
        main_layout.set_orientation(Orientation::Horizontal);

        let root = this.create_root_dock();
        root.set_id("Root".to_string());
        root.set_is_collapsable(false);

        match preset {
            WorkspacePreset::TelegramClassic => {
                // Spacious, unmistakable Telegram Desktop 2-pane workspace:
                // Left Chats/Contacts (24%) + Full-Width Active Chat (76%) with FerroText / PDF / Markdown tabs,
                // while Shared Files, Global Search, Telemetry, and Voice Stage stay cleanly edge-pinned on demand!
                left_dock.set_proportion(0.25);
                primary_docs.set_proportion(0.75);
                primary_docs.set_active_dockable(Some(chat_doc.clone()));
                primary_docs.set_visible_dockables(Some(this.create_list(vec![
                    Some(chat_doc),
                    Some(code_doc),
                    Some(pdf_doc),
                    Some(md_doc),
                ])));

                main_layout.set_visible_dockables(Some(this.create_list(vec![
                    Some(left_dock as Rc<dyn IDockable>),
                    Some(ProportionalDockSplitter::new() as Rc<dyn IDockable>),
                    Some(primary_docs.clone() as Rc<dyn IDockable>),
                ])));

                root.set_left_pinned_dockables(Some(this.create_list(Vec::new())));
                root.set_right_pinned_dockables(Some(this.create_list(vec![
                    Some(files_tool),
                    Some(search_tool),
                    Some(telemetry_tool),
                ])));
                root.set_top_pinned_dockables(Some(this.create_list(Vec::new())));
                root.set_bottom_pinned_dockables(Some(this.create_list(vec![Some(voice_tool)])));
            }
            WorkspacePreset::DeveloperIde => {
                // Spacious 3-pane Developer Split: Chats (23.5%) + Active Chat (36%) + FerroText/PDF/MD (40.5%),
                // with Shared Files, Search, Telemetry, and Voice Stage cleanly edge-pinned!
                left_dock.set_proportion(0.235);

                primary_docs.set_proportion(0.47);
                primary_docs.set_active_dockable(Some(chat_doc.clone()));
                primary_docs.set_visible_dockables(Some(this.create_list(vec![Some(chat_doc)])));

                let secondary = DocumentDock::new();
                secondary.set_id("SecondaryDocuments".to_string());
                secondary.set_is_collapsable(false);
                secondary.set_proportion(0.53);
                secondary.set_active_dockable(Some(code_doc.clone()));
                secondary.set_visible_dockables(Some(this.create_list(vec![
                    Some(code_doc),
                    Some(pdf_doc),
                    Some(md_doc),
                ])));
                secondary_docs_opt = Some(secondary.clone());

                let split_docs = ProportionalDock::new();
                split_docs.set_orientation(Orientation::Horizontal);
                split_docs.set_proportion(0.765);
                split_docs.set_visible_dockables(Some(this.create_list(vec![
                    Some(primary_docs.clone() as Rc<dyn IDockable>),
                    Some(ProportionalDockSplitter::new() as Rc<dyn IDockable>),
                    Some(secondary as Rc<dyn IDockable>),
                ])));

                main_layout.set_visible_dockables(Some(this.create_list(vec![
                    Some(left_dock as Rc<dyn IDockable>),
                    Some(ProportionalDockSplitter::new() as Rc<dyn IDockable>),
                    Some(split_docs as Rc<dyn IDockable>),
                ])));

                root.set_left_pinned_dockables(Some(this.create_list(Vec::new())));
                root.set_right_pinned_dockables(Some(this.create_list(vec![
                    Some(files_tool),
                    Some(search_tool),
                    Some(telemetry_tool),
                ])));
                root.set_top_pinned_dockables(Some(this.create_list(Vec::new())));
                root.set_bottom_pinned_dockables(Some(this.create_list(vec![Some(voice_tool)])));
            }
            WorkspacePreset::DocumentStudio => {
                // Wide Split: Chats on left (23.5%), Chat + PDF Viewer/Markdown Studio side-by-side!
                left_dock.set_proportion(0.235);
                left_dock.set_visible_dockables(Some(this.create_list(vec![
                    Some(chats_tool),
                    Some(files_tool),
                    Some(search_tool),
                ])));

                primary_docs.set_proportion(0.42);
                primary_docs.set_active_dockable(Some(chat_doc.clone()));
                primary_docs.set_visible_dockables(Some(this.create_list(vec![Some(chat_doc)])));

                let secondary = DocumentDock::new();
                secondary.set_id("SecondaryDocuments".to_string());
                secondary.set_is_collapsable(false);
                secondary.set_proportion(0.58);
                secondary.set_active_dockable(Some(pdf_doc.clone()));
                secondary.set_visible_dockables(Some(this.create_list(vec![
                    Some(pdf_doc),
                    Some(md_doc),
                    Some(code_doc),
                ])));
                secondary_docs_opt = Some(secondary.clone());

                let docs_row = ProportionalDock::new();
                docs_row.set_orientation(Orientation::Horizontal);
                docs_row.set_proportion(0.765);
                docs_row.set_visible_dockables(Some(this.create_list(vec![
                    Some(primary_docs.clone() as Rc<dyn IDockable>),
                    Some(ProportionalDockSplitter::new() as Rc<dyn IDockable>),
                    Some(secondary as Rc<dyn IDockable>),
                ])));

                main_layout.set_visible_dockables(Some(this.create_list(vec![
                    Some(left_dock as Rc<dyn IDockable>),
                    Some(ProportionalDockSplitter::new() as Rc<dyn IDockable>),
                    Some(docs_row as Rc<dyn IDockable>),
                ])));

                root.set_left_pinned_dockables(Some(this.create_list(Vec::new())));
                root.set_right_pinned_dockables(Some(this.create_list(vec![
                    Some(contacts_tool),
                    Some(telemetry_tool),
                ])));
                root.set_top_pinned_dockables(Some(this.create_list(Vec::new())));
                root.set_bottom_pinned_dockables(Some(this.create_list(vec![Some(voice_tool)])));
            }
            WorkspacePreset::FocusChat => {
                // Full-width focus workspace with Left/Right/Bottom tools pinned neatly to edges!
                primary_docs.set_proportion(1.0);
                primary_docs.set_active_dockable(Some(chat_doc.clone()));
                primary_docs.set_visible_dockables(Some(this.create_list(vec![
                    Some(chat_doc),
                    Some(code_doc),
                    Some(pdf_doc),
                    Some(md_doc),
                ])));

                main_layout.set_visible_dockables(Some(this.create_list(vec![
                    Some(primary_docs.clone() as Rc<dyn IDockable>),
                ])));

                root.set_left_pinned_dockables(Some(this.create_list(vec![
                    Some(chats_tool),
                    Some(contacts_tool),
                ])));
                root.set_right_pinned_dockables(Some(this.create_list(vec![
                    Some(files_tool),
                    Some(search_tool),
                    Some(telemetry_tool),
                ])));
                root.set_top_pinned_dockables(Some(this.create_list(Vec::new())));
                root.set_bottom_pinned_dockables(Some(this.create_list(vec![Some(voice_tool)])));
            }
        }

        root.set_active_dockable(Some(main_layout.clone()));
        root.set_default_dockable(Some(main_layout.clone()));
        root.set_visible_dockables(Some(this.create_list(vec![Some(main_layout)])));
        root.set_pinned_dock(None);

        this.primary_docs.replace(Some(primary_docs));
        this.secondary_docs.replace(secondary_docs_opt);
        this.root_dock.replace(Some(root.clone()));
        Some(root)
    }

    fn create_window_from(
        this: &Self,
        dockable: Option<Rc<dyn IDockable>>,
    ) -> Option<Rc<dyn IDockWindow>> {
        let window = this.base.base().create_window_from(dockable);
        if let Some(window) = &window {
            window.set_title("FerroGram · Floating Pane".into());
        }
        window
    }

    fn init_layout(this: &Self, layout: Rc<dyn IDockable>) {
        let hosts: HostWindowLocatorMap = Rc::new(RefCell::new(HashMap::new()));
        hosts.borrow_mut().insert(
            "IDockWindow".into(),
            Some(Rc::new(|| {
                Some(if DockSettings::use_managed_windows() {
                    ManagedHostWindow::new() as Rc<dyn IHostWindow>
                } else {
                    HostWindow::as_host_window(HostWindow::new())
                })
            })),
        );
        this.set_host_window_locator(Some(hosts));
        this.base.base().init_layout(layout);
    }
}

impl_factory!(FerroGramDockFactory);

/// High-level controller owning a `DockControl` and its `FerroGramDockFactory`.
pub struct FerroGramDockController {
    dock_control: Ref<DockControl>,
    factory: Rc<FerroGramDockFactory>,
    preset: Cell<WorkspacePreset>,
}

impl FerroGramDockController {
    /// Creates a new `DockControl`, installs the declarative `DockPaneLocator`, and initializes
    /// the requested workspace preset.
    pub fn new(preset: WorkspacePreset, render_pane: PaneViewFn) -> Rc<Self> {
        ferrodock::register_types();
        let locator = DockPaneLocator::new(render_pane);

        // Register globally on Application so detached floating HostWindows resolve panes too.
        if let Some(app) = Application::current() {
            app.data_templates().add(locator.as_data_template());
        }

        let factory = FerroGramDockFactory::new(preset);
        let dock_control = DockControl::new();
        dock_control
            .data_templates()
            .add(locator.as_data_template());
        dock_control.set_factory(Some(factory.clone() as Rc<dyn IFactory>));

        let controller = Rc::new(Self {
            dock_control,
            factory,
            preset: Cell::new(preset),
        });
        controller.apply_preset(preset);
        controller
    }

    pub fn dock_control(&self) -> Ref<DockControl> {
        self.dock_control.clone()
    }

    pub fn preset(&self) -> WorkspacePreset {
        self.preset.get()
    }

    /// Rebuilds the entire FerroDock layout to match `preset`.
    pub fn apply_preset(&self, preset: WorkspacePreset) {
        self.preset.set(preset);
        self.factory.set_preset(preset);
        if let Some(root) = self.factory.create_layout() {
            self.factory.init_layout(root.clone());
            self.dock_control
                .set_layout(Some(root as Rc<dyn IDock>));
        }
    }

    /// Finds an existing dockable by ID inside the active layout tree (non-pinned).
    pub fn find_by_id(&self, target_id: &str) -> Option<Rc<dyn IDockable>> {
        let root = self.factory.root_dock()?;
        let wanted = target_id.to_string();
        self.factory.find_dockable(
            Some(root),
            Some(Rc::new(move |dockable| {
                dockable.is_some_and(|d| d.id() == wanted)
            })),
        )
    }

    /// Finds an existing edge-pinned dockable by ID across all four pinned strips of the root dock.
    pub fn find_pinned_by_id(&self, target_id: &str) -> Option<Rc<dyn IDockable>> {
        let root = self.factory.root_dock()?;
        let lists = [
            root.left_pinned_dockables(),
            root.right_pinned_dockables(),
            root.top_pinned_dockables(),
            root.bottom_pinned_dockables(),
        ];
        for list in lists.into_iter().flatten() {
            for item in list.iter() {
                if let Some(dockable) = item {
                    if dockable.id() == target_id {
                        return Some(dockable);
                    }
                }
            }
        }
        None
    }

    /// Opens or focuses a document tab (`chat:*`, `code:*`, `pdf:*`, `md:*`).
    /// In split presets (`DeveloperIde`, `DocumentStudio`), rich workbenches (`code:*`, `pdf:*`, `md:*`)
    /// open automatically in the right split dock alongside the active chat!
    pub fn open_or_focus_document(&self, id: &str, title: &str) {
        if let Some(root) = self.factory.root_dock() {
            self.factory.hide_previewing_dockables(Some(root));
        }

        if let Some(existing) = self.find_by_id(id) {
            self.factory.set_active_dockable(Some(existing.clone()));
            if let Some(root) = self.factory.root_dock() {
                self.factory
                    .set_focused_dockable(Some(root as Rc<dyn IDock>), Some(existing));
            }
            return;
        }

        let is_workbench =
            id.starts_with("code:") || id.starts_with("pdf:") || id.starts_with("md:");
        let target_dock = if is_workbench {
            self.factory
                .secondary_document_dock()
                .or_else(|| self.factory.primary_document_dock())
        } else {
            self.factory
                .primary_document_dock()
                .or_else(|| self.factory.secondary_document_dock())
        };

        let Some(doc_dock) = target_dock else {
            return;
        };

        let doc = FerroGramDockFactory::make_doc(id, title, true);
        self.factory
            .add_dockable(Some(doc_dock.clone() as Rc<dyn IDock>), Some(doc.clone()));
        self.factory.set_active_dockable(Some(doc.clone()));
        if let Some(root) = self.factory.root_dock() {
            self.factory
                .set_focused_dockable(Some(root as Rc<dyn IDock>), Some(doc));
        }
    }

    /// Focuses one of the docked or edge-pinned tool panes (e.g. `PANE_SEARCH`, `PANE_SHARED_FILES`,
    /// `PANE_TELEMETRY`, `PANE_VOICE_STAGE`, `PANE_CHATS`, `PANE_CONTACTS`).
    pub fn focus_tool(&self, id: &str) {
        // First check edge-pinned tool strips so clicking Search / Voice / Telemetry / Shared Files
        // in the navigation rail smoothly reveals its pinned FerroDock overlay!
        if let Some(pinned) = self.find_pinned_by_id(id) {
            self.factory.preview_pinned_dockable(Some(pinned));
            return;
        }
        if let Some(root) = self.factory.root_dock() {
            self.factory.hide_previewing_dockables(Some(root.clone()));
            if let Some(existing) = self.find_by_id(id) {
                self.factory.set_active_dockable(Some(existing.clone()));
                self.factory
                    .set_focused_dockable(Some(root as Rc<dyn IDock>), Some(existing));
            }
        }
    }

    /// Counts currently open document tabs across primary & secondary document docks.
    pub fn document_tab_count(&self) -> usize {
        let count_of = |dock: Option<Rc<dyn IDocumentDock>>| -> usize {
            dock.and_then(|d| d.visible_dockables())
                .map(|list| list.count())
                .unwrap_or(0)
        };
        count_of(self.factory.primary_document_dock())
            + count_of(self.factory.secondary_document_dock())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_factory_creates_all_four_presets_cleanly() {
        for preset in WorkspacePreset::ALL {
            let factory = FerroGramDockFactory::new(preset);
            let root = factory.create_layout().expect("preset layout created");
            factory.init_layout(root.clone());
            assert!(factory.primary_document_dock().is_some());
            if matches!(
                preset,
                WorkspacePreset::DeveloperIde | WorkspacePreset::DocumentStudio
            ) {
                assert!(factory.secondary_document_dock().is_some());
            }
        }
    }

    #[test]
    fn dock_focus_tool_opens_edge_pinned_panes_and_hides_on_docked_focus() {
        let factory = FerroGramDockFactory::new(WorkspacePreset::TelegramClassic);
        let root = factory.create_layout().expect("layout created");
        factory.init_layout(root.clone());

        let pinned_ids = [
            PANE_SHARED_FILES,
            PANE_SEARCH,
            PANE_TELEMETRY,
            PANE_VOICE_STAGE,
        ];
        for id in pinned_ids {
            let lists = [
                root.left_pinned_dockables(),
                root.right_pinned_dockables(),
                root.top_pinned_dockables(),
                root.bottom_pinned_dockables(),
            ];
            let found = lists
                .into_iter()
                .flatten()
                .flat_map(|list| list.iter().collect::<Vec<_>>())
                .flatten()
                .find(|d| d.id() == id)
                .unwrap_or_else(|| panic!("expected pinned pane {id}"));

            let (_, _, pw, ph) = found.get_pinned_bounds();
            assert!(
                pw >= 300.0 && ph >= 140.0,
                "expected spacious pinned_bounds for {id}, got {pw}x{ph}"
            );

            factory.preview_pinned_dockable(Some(found));
            let active_pinned = root
                .pinned_dock()
                .and_then(|pd| pd.active_dockable())
                .map(|d| d.id());
            assert_eq!(active_pinned.as_deref(), Some(id));
        }

        factory.hide_previewing_dockables(Some(root.clone()));
        let remaining = root
            .pinned_dock()
            .and_then(|pd| pd.visible_dockables())
            .map(|l| l.count())
            .unwrap_or(0);
        assert_eq!(remaining, 0);
    }
}
