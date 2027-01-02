//! The documents of the workspace, on the docking library.

use crate::drop_places;
use ferrodock::controls::{DockControl, DockTarget, DocumentTabStripItem, DragPreviewControl, HostWindow, ManagedHostWindow};
use ferrodock::settings::DockSettings;
use ferrodock_model::controls::*;
use ferrodock_model::core::*;
use ferrodock_model::{FactoryBase, FactoryBaseImpl};
use ferrodock_model_reactiveui::controls::{Document, DocumentDock, ProportionalDock};
use ferrodock_model_reactiveui::{impl_factory, Factory, FactoryImpl};
use ferroui_base::data::core::{ValueType, ValueTypes};
use ferroui_base::input::InputElement;
use ferroui_base::interactivity::RoutingStrategies;
use ferroui_base::styling::{Selectors, Setter, Style};
use ferroui_base::{BoxedValue, Point, Ref, Size};
use ferroui_controls::templates::{IDataTemplate, ITemplateWithParam};
use ferroui_controls::automation::AutomationProperties;
use ferroui_controls::{Application, Button, Control};
use ferroui_view::{signal, ComponentHost, Element, Signal};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

/// The document that always stays.
pub const MAIN: &str = "main";

/// Makes the view of a document from its identifier.
pub type DocumentView = Rc<dyn Fn(&str) -> Element>;

/// Finds the view of a document for the docking controls, in the window and in floating ones.
struct Views {
    this: Weak<Self>,
    view: DocumentView,
}

impl Views {
    fn template(&self) -> Rc<dyn IDataTemplate> {
        self.this.upgrade().expect("the template is alive")
    }
}

fn dockable(data: &BoxedValue) -> Option<Rc<dyn IDockable>> {
    let value = ValueTypes::try_cast(data, ValueType::of::<Rc<dyn IDockable>>())?;
    value.downcast_ref::<Rc<dyn IDockable>>().cloned()
}

impl ITemplateWithParam<Option<BoxedValue>, Option<Ref<Control>>> for Views {
    fn build(&self, data: &Option<BoxedValue>) -> Option<Ref<Control>> {
        let id = dockable(data.as_ref()?)?.id();
        let view = self.view.clone();
        Some(ComponentHost::with_view(move || view(&id)).upcast())
    }
}

impl IDataTemplate for Views {
    fn match_(&self, data: Option<&BoxedValue>) -> bool {
        data.and_then(dockable).is_some_and(|dockable| dockable.as_document().is_some())
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

/// Makes the layout: one group of tabs, which the user may split.
struct Layout {
    base: Factory,
    documents: RefCell<Option<Rc<dyn IDocumentDock>>>,
    root: RefCell<Option<Rc<dyn IRootDock>>>,
}

impl Layout {
    fn new() -> Rc<Self> {
        Rc::new_cyclic(|runtime| Self {
            base: Factory::construct(runtime.clone()),
            documents: RefCell::new(None),
            root: RefCell::new(None),
        })
    }

    fn document(id: &str, title: &str) -> Rc<dyn IDockable> {
        let document = Document::new();
        document.set_id(id.to_string());
        document.set_title(title.to_string());
        document.set_can_close(id != MAIN);
        // A page has one window: there a tab splits the space or goes back to its place.
        document.set_can_float(id != MAIN && !cfg!(target_family = "wasm"));
        document.set_can_drag(true);
        document.set_can_drop(true);
        document
    }
}

impl FactoryBaseImpl for Layout {
    fn factory_base(&self) -> &FactoryBase {
        self.base.base()
    }
}

impl FactoryImpl for Layout {
    fn factory(&self) -> &Factory {
        &self.base
    }

    /// A group of tabs, the first one and those made by a split.
    fn create_document_dock(_: &Self) -> Rc<dyn IDocumentDock> {
        let documents = DocumentDock::new();
        documents.set_min_width(300.0);
        documents.set_min_height(220.0);
        documents
    }

    fn create_layout(this: &Self) -> Option<Rc<dyn IRootDock>> {
        let main = Self::document(MAIN, "Chat");
        let documents = this.create_document_dock();
        documents.set_id("Documents".to_string());
        documents.set_is_collapsable(false);
        documents.set_can_create_document(false);
        documents.set_enable_window_drag(false);
        documents.set_active_dockable(Some(main.clone()));
        documents.set_visible_dockables(Some(this.create_list(vec![Some(main)])));

        let row = ProportionalDock::new();
        row.set_id("Row".to_string());
        row.set_orientation(Orientation::Horizontal);
        row.set_is_collapsable(false);
        row.set_visible_dockables(Some(this.create_list(vec![Some(documents.clone() as Rc<dyn IDockable>)])));

        let root = this.create_root_dock();
        root.set_id("Root".to_string());
        root.set_is_collapsable(false);
        // The groups of tabs are split where the pointer is, and not at the outer edges as well.
        root.set_enable_global_docking(false);
        root.set_active_dockable(Some(row.clone()));
        root.set_default_dockable(Some(row.clone()));
        root.set_visible_dockables(Some(this.create_list(vec![Some(row)])));

        this.documents.replace(Some(documents));
        this.root.replace(Some(root.clone()));
        Some(root)
    }

    fn create_window_from(this: &Self, dockable: Option<Rc<dyn IDockable>>) -> Option<Rc<dyn IDockWindow>> {
        let window = this.base.base().create_window_from(dockable);
        if let Some(window) = &window {
            window.set_title("FerroGram".into());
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

impl_factory!(Layout);

/// A tab that is being dragged.
#[derive(Clone, Debug, PartialEq)]
pub struct Dragged {
    pub title: String,
    /// The pointer, from the corner of the documents.
    pub at: Point,
    /// The space of the documents.
    pub room: Size,
}

/// The cross of a tab is a drawing, so that what it does is said to a screen reader.
fn named_cross() -> Ref<Style> {
    let cross = Selectors::is::<DocumentTabStripItem>().descendant().of_type::<Button>();
    Style::with_setters(cross, [Setter::new(AutomationProperties::name_property(), Some("Close".to_string()))])
}

/// The open documents.
pub struct Documents {
    control: Ref<DockControl>,
    layout: Rc<Layout>,
    /// The identifier of the document in front.
    pub active: Signal<String>,
    /// The identifiers of all documents, the main one first.
    pub open: Signal<Vec<String>>,
    /// The tab under the pointer while it is dragged.
    pub dragged: Signal<Option<Dragged>>,
}

impl Documents {
    pub fn new(view: DocumentView) -> Rc<Self> {
        ferrodock::register_types();
        let views = Rc::new_cyclic(|this| Views { this: this.clone(), view });
        // Floating windows look for the template in the application.
        if let Some(app) = Application::current() {
            app.data_templates().add(views.template());
            // A page has one window, so the application shows itself what is dragged.
            if cfg!(target_family = "wasm") {
                app.resources().set(DragPreviewControl::TYPE, Some(Rc::new(drop_places::no_preview())));
            }
        }
        let layout = Layout::new();
        let control = DockControl::new();
        control.data_templates().add(views.template());
        control.styles().add(named_cross());
        control.set_factory(Some(layout.clone() as Rc<dyn IFactory>));
        if let Some(root) = layout.create_layout() {
            layout.init_layout(root.clone());
            control.set_layout(Some(root as Rc<dyn IDock>));
        }

        let this = Rc::new(Self {
            control,
            layout,
            active: signal(MAIN.to_string()),
            open: signal(vec![MAIN.to_string()]),
            dragged: signal(None),
        });
        show_tabs(false);
        this.follow_drag();
        let base = this.layout.base.base();
        let weak = Rc::downgrade(&this);
        let _ = base.active_dockable_changed(Rc::new(move |e| {
            let document = e.dockable().and_then(|dockable| dockable.as_document());
            if let (Some(this), Some(document)) = (weak.upgrade(), document) {
                if this.active.is_alive() {
                    this.active.set_if_changed(document.id());
                }
            }
        }));
        let weak = Rc::downgrade(&this);
        let _ = base.dockable_closed(Rc::new(move |e| {
            if let (Some(this), Some(dockable)) = (weak.upgrade(), e.dockable()) {
                this.forget(&dockable.id());
            }
        }));
        this
    }

    pub fn control(&self) -> Ref<DockControl> {
        self.control.clone()
    }

    /// Shows the places for a dragged tab in this color.
    pub fn set_accent(&self, accent: u32) {
        DockTarget::set_target_theme(&self.control, Some(drop_places::places(accent)));
    }

    fn follow_drag(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let _ = self.control.add_handler_with(
            InputElement::pointer_moved_event(),
            move |_, e| {
                let Some(this) = weak.upgrade().filter(|this| this.dragged.is_alive()) else { return };
                if !this.control.is_dragging_dock() {
                    return;
                }
                let at = e.get_position(Some(&this.control));
                // The tab was pressed first, which brought its document to the front.
                let known = this.dragged.with_untracked(|dragged| dragged.as_ref().map(|dragged| dragged.title.clone()));
                let title = known.or_else(|| this.find(&this.active.get_untracked()).map(|document| document.title()));
                this.dragged.set_if_changed(Some(Dragged { title: title.unwrap_or_default(), at, room: this.control.bounds().size() }));
            },
            RoutingStrategies::BUBBLE,
            true,
        );
        let weak = Rc::downgrade(self);
        let changed = self.control.property_changed(move |change| {
            if change.property() != DockControl::is_dragging_dock_property().as_property() {
                return;
            }
            if let Some(this) = weak.upgrade().filter(|this| this.dragged.is_alive() && !this.control.is_dragging_dock()) {
                this.dragged.set_if_changed(None);
            }
        });
        let _ = changed.detach();
    }

    fn forget(&self, id: &str) {
        if id == MAIN || !self.open.is_alive() {
            return;
        }
        self.open.update(|open| open.retain(|known| known != id));
        show_tabs(self.open.with_untracked(Vec::len) > 1);
        if self.active.get_untracked() == id {
            self.active.set(MAIN.to_string());
        }
    }

    pub fn find(&self, id: &str) -> Option<Rc<dyn IDockable>> {
        let wanted = id.to_string();
        let same = move |dockable: Option<Rc<dyn IDockable>>| dockable.is_some_and(|dockable| dockable.id() == wanted);
        // The layout knows its floated windows as well, and is there while a phone shows no tabs. A search
        // over the controls finds only what is on the screen.
        let root = self.layout.root.borrow().clone();
        self.layout.base.base().find_dockable(root.map(|root| root as Rc<dyn IDock>), Some(Rc::new(same)))
    }

    /// Brings a document to the front, and opens it first when it is not there.
    pub fn show(&self, id: &str, title: &str) {
        let layout = &self.layout;
        let document = self.find(id).unwrap_or_else(|| {
            let document = Layout::document(id, title);
            let group = layout.documents.borrow().clone();
            layout.add_dockable(group.map(|group| group as Rc<dyn IDock>), Some(document.clone()));
            self.open.update(|open| open.push(id.to_string()));
            show_tabs(true);
            document
        });
        layout.set_active_dockable(Some(document.clone()));
        let root = layout.root.borrow().clone();
        layout.set_focused_dockable(root.map(|root| root as Rc<dyn IDock>), Some(document));
        self.active.set_if_changed(id.to_string());
    }

    pub fn close(&self, id: &str) {
        if id == MAIN {
            return;
        }
        if let Some(document) = self.find(id) {
            self.layout.close_dockable(Some(document));
        }
        self.forget(id);
    }

    pub fn set_title(&self, id: &str, title: &str) {
        if let Some(document) = self.find(id) {
            if document.title() != title {
                document.set_title(title.to_string());
            }
        }
    }
}

/// One document needs no tabs.
fn show_tabs(visible: bool) {
    if let Some(app) = Application::current() {
        app.resources().set("DockDocumentControlTabStripVisible", Some(Rc::new(visible)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferroui_view::prelude::*;

    #[test]
    fn documents_open_once_and_the_main_one_stays() {
        let owner = Owner::new_root();
        owner.with(|| {
            let documents = Documents::new(Rc::new(|id: &str| text_block().text(id.to_string()).into_element()));
            documents.show("chat:1", "First");
            documents.show("chat:2", "Second");
            documents.show("chat:1", "First");
            assert_eq!(documents.open.get_untracked(), ["main", "chat:1", "chat:2"]);
            assert_eq!(documents.active.get_untracked(), "chat:1");

            documents.set_title("chat:2", "Renamed");
            assert_eq!(documents.find("chat:2").map(|document| document.title()).as_deref(), Some("Renamed"));

            // A phone shows one page and no tabs.
            documents.layout.dock_controls().clear();
            documents.show(MAIN, "Third");
            documents.show("chat:1", "First");
            assert_eq!(documents.open.get_untracked(), ["main", "chat:1", "chat:2"]);

            documents.close("chat:1");
            documents.close(MAIN);
            assert_eq!(documents.open.get_untracked(), ["main", "chat:2"]);
            assert!(documents.find("chat:1").is_none());
            assert!(documents.find(MAIN).is_some());
        });
        owner.dispose();
    }
}
