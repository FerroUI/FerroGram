//! Pages of the web and documents, shown by the web engine of the system inside the window.

use crate::common::*;
use ferroui_controls_webview::{CoreWebView2EnvironmentOptions, WebView2, WebViewAirspaceMode, WebViewFrameAccess};

struct Kept {
    text: String,
    own: bool,
}

impl Drop for Kept {
    fn drop(&mut self) {
        if self.own {
            host().release_address(&self.text);
        }
    }
}

/// An address that a player or a page of the web opens: of a site, or of a file in memory, which
/// has it as long as somebody holds this.
#[derive(Clone)]
pub struct FileAddress(Rc<Kept>);

impl FileAddress {
    pub fn of_site(address: &str) -> Self {
        Self(Rc::new(Kept { text: address.to_string(), own: false }))
    }

    pub fn of_file(name: &str, mime: &str, bytes: &Blob) -> Option<Self> {
        let text = host().address_of(name, mime, bytes.0.clone())?;
        Some(Self(Rc::new(Kept { text, own: true })))
    }

    /// The address of the file of a document, once the file is here.
    pub fn of_document(document: &Document, mime: &str) -> Option<Self> {
        if let ferrogram_core::FileSource::Url(url) = &document.file.source {
            return Some(Self::of_site(&host().site_address(url)?));
        }
        let blob = client().file(&document.file).with(|state| state.blob().cloned())?;
        Self::of_file(&document.name, mime, &blob)
    }

    pub fn text(&self) -> &str {
        &self.0.text
    }

    /// Whether it is a file of the application and not of a site.
    pub fn is_own(&self) -> bool {
        self.0.own
    }
}

impl PartialEq for FileAddress {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// What a page is made of.
#[derive(Clone, Debug, PartialEq)]
pub enum PageSource {
    Address(String),
    /// A document of the application itself.
    Text(&'static str),
}

/// A page. What the application draws over it stays above it.
///
/// `script` runs in the page before its own, where the engine allows that. `made` gets the view
/// before the page is asked for.
#[component]
pub fn WebPlace(
    source: PageSource,
    access: WebViewFrameAccess,
    #[prop(default = String::new())] script: String,
    #[prop(default = None)] made: Option<Rc<dyn Fn(&Ref<WebView2>)>>,
) -> Element {
    let view = WebView2::new();
    let options = CoreWebView2EnvironmentOptions {
        frame_access: access,
        document_script: Some(script).filter(|script| !script.is_empty()),
        ..Default::default()
    };
    view.set_environment_options(options);
    // The frames of the page are textures where the engine of the system gives them.
    view.set_airspace_mode(WebViewAirspaceMode::GpuSurface);
    if let Some(made) = made {
        made(&view);
    }
    match source {
        PageSource::Address(address) => view.set_source(Some(address)),
        PageSource::Text(text) => view.navigate_to_string(text),
    }
    view.into_element()
}
