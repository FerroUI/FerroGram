//! The look of FerroGram: its colours on top of the WinUI 3, docking and Markdown themes.
//!
//! [`install`] adds the themes to the application once. [`apply`] sets the colours and may be
//! called again at any time; what is on the screen follows.

pub mod palette;
pub mod tokens;

pub use palette::{contrast, mix, over, with_alpha, Accent, Palette, Theme, Wallpaper, ACCENTS, WALLPAPERS};
pub use tokens::{Font, Radius};

use ferrodock::themes::fluent::DockFluentTheme;
use ferrodock::themes::DockDensityStyle;
use ferroui_base::controls::ResourcesChangedEventArgs;
use ferroui_base::layout::{HorizontalAlignment, Layoutable, VerticalAlignment};
use ferroui_base::styling::Style;
use ferroui_base::{AnyValue, CornerRadius, Ref, Thickness};
use ferroui_controls::presenters::ContentPresenter;
use ferroui_controls::primitives::TemplatedControl;
use ferroui_controls::{Application, Border, Button, ContentControl, MenuItem, TextBox, ThemeVariantScope};
use ferroui_controls_markdown::MarkdownTextBlockWinUITheme;
use ferroui_themes_winui::WinUITheme;
use ferroui_view::prelude::*;
use std::rc::Rc;

/// Adds the themes and the style classes to the application.
pub fn install(app: &Application, theme: Theme) {
    let winui = WinUITheme::new();
    winui.set_use_system_high_contrast(false);
    let dock = DockFluentTheme::new();
    dock.set_density_style(DockDensityStyle::Normal);

    let styles = app.styles();
    styles.add(winui.as_style());
    styles.add(dock.as_style());
    styles.add(MarkdownTextBlockWinUITheme::new().as_style());
    for style in classes() {
        styles.add(style);
    }
    apply(app, theme);
}

/// The grounds of menus, drop downs and hints, and the lines around them.
const RAISED: [&str; 5] = [
    "MenuFlyoutPresenterBackground",
    "FlyoutPresenterBackground",
    "ComboBoxDropDownBackground",
    "ToolTipBackground",
    "ToolTipBackgroundBrush",
];
const RAISED_EDGES: [&str; 3] = ["MenuFlyoutPresenterBorderBrush", "FlyoutBorderThemeBrush", "ToolTipBorderBrush"];

/// Keeps what is in `scope`, its menus and hints included, dark in every theme: it lies on a picture
/// or a video.
pub fn darken(scope: &ThemeVariantScope) {
    let dark = Theme { dark: true, ..Theme::default() };
    scope.set_requested_theme_variant(Some(dark.variant()));
    let (p, resources) = (dark.palette(), scope.resources());
    for (keys, argb) in [(&RAISED[..], p.surface_elevated), (&RAISED_EDGES[..], p.border_subtle)] {
        for key in keys {
            resources.set(*key, Some(Rc::new(Palette::brush(argb)) as Rc<dyn AnyValue>));
        }
    }
}

/// Sets the colours of a theme.
pub fn apply(app: &Application, theme: Theme) {
    let p = theme.palette();
    app.set_requested_theme_variant(Some(theme.variant()));

    let resources = app.resources();
    let set = |key: &str, value: Rc<dyn AnyValue>| {
        resources.set(key, Some(value));
    };
    let color = |keys: &[&str], argb: u32| {
        for key in keys {
            set(key, Rc::new(Palette::color(argb)));
        }
    };
    let brush = |keys: &[&str], argb: u32| {
        for key in keys {
            set(key, Rc::new(Palette::brush(argb)));
        }
    };
    let number = |key: &str, value: f64| set(key, Rc::new(value));
    let thickness = |key: &str, value: Thickness| set(key, Rc::new(value));

    // WinUI.
    color(&["SystemAccentColor"], p.accent);
    color(
        &["SystemAccentColorLight1", "SystemAccentColorLight2", "SystemAccentColorLight3"],
        p.accent_light,
    );
    color(
        &["SystemAccentColorDark1", "SystemAccentColorDark2", "SystemAccentColorDark3"],
        p.accent_dark,
    );
    color(&["SolidBackgroundFillColorBase"], p.window_bg);
    color(&["SolidBackgroundFillColorSecondary"], p.sidebar_bg);
    color(&["SolidBackgroundFillColorTertiary"], p.surface_elevated);
    brush(&["ApplicationPageBackgroundThemeBrush"], p.window_bg);
    brush(&RAISED, p.surface_elevated);
    brush(&RAISED_EDGES, p.border_subtle);
    brush(
        &[
            "TextControlBackground",
            "TextControlBackgroundPointerOver",
            "TextControlBackgroundFocused",
            "ComboBoxBackground",
        ],
        p.input_bg,
    );
    brush(&["TextControlBorderBrush", "TextControlBorderBrushPointerOver"], p.border_subtle);
    brush(&["TextControlBorderBrushFocused"], p.accent);
    brush(
        &[
            "TextControlPlaceholderForeground",
            "TextControlPlaceholderForegroundPointerOver",
            "TextControlPlaceholderForegroundFocused",
        ],
        p.text_secondary,
    );
    brush(&["TextControlSelectionHighlightColor"], p.selection_bg);
    thickness("TextControlBorderThemeThicknessFocused", Thickness::uniform(1.0));
    set("ControlCornerRadius", Rc::new(CornerRadius::uniform(Radius::CONTROL)));
    set("OverlayCornerRadius", Rc::new(CornerRadius::uniform(Radius::SURFACE)));

    // Docking: panels and chats lie on one surface with thin lines between them.
    brush(
        &[
            "DockThemeBackgroundBrush",
            "DockThemeControlBackgroundBrush",
            "DockSurfaceSidebarBrush",
            "DockSurfacePanelBrush",
            "DockSurfaceHeaderBrush",
            "DockSurfaceHeaderActiveBrush",
            "DockDocumentTabStripBackgroundBrush",
        ],
        p.sidebar_bg,
    );
    brush(&["DockSurfaceWorkbenchBrush", "DockSurfaceEditorBrush"], p.window_bg);
    brush(
        &[
            "DockThemeBorderLowBrush",
            "DockBorderSubtleBrush",
            "DockBorderStrongBrush",
            "DockSeparatorBrush",
            "DockSplitterIdleBrush",
            "DockDocumentContentBorderBrush",
        ],
        p.divider,
    );
    brush(
        &[
            "DockThemeAccentBrush",
            "DockApplicationAccentBrushLow",
            "DockApplicationAccentBrushMed",
            "DockSplitterHoverBrush",
            "DockSplitterDragBrush",
            "DockTabActiveIndicatorBrush",
        ],
        p.accent,
    );
    brush(
        &["DockApplicationAccentBrushHigh", "DockTabCloseHoverBackgroundBrush", "DockChromeButtonDangerHoverBrush"],
        p.danger,
    );
    brush(&["DockApplicationAccentBrushIndicator", "DockTargetIndicatorBrush"], p.selection_bg);
    brush(&["DockApplicationAccentForegroundBrush"], p.text_on_accent);
    brush(&["DockTabBackgroundBrush", "DockChromeGripBrush"], 0);
    brush(&["DockTabHoverBackgroundBrush", "DockChromeButtonHoverBackgroundBrush"], p.card_hover);
    brush(&["DockTabActiveBackgroundBrush", "DockChromeButtonPressedBackgroundBrush"], p.accent_subtle);
    brush(
        &[
            "DockThemeForegroundBrush",
            "DockTabSelectedForegroundBrush",
            "DockTabActiveForegroundBrush",
            "DockDocumentTabSelectedForegroundBrush",
            "DockDocumentTabPointerOverForegroundBrush",
            "DockDocumentTabClosePointerOverForegroundBrush",
        ],
        p.text_primary,
    );
    brush(
        &[
            "DockTabForegroundBrush",
            "DockChromeButtonForegroundBrush",
            "DockDocumentTabCloseSelectedForegroundBrush",
        ],
        p.text_secondary,
    );
    number("DockTabHeight", 36.0);
    number("DockTabHorizontalPadding", 12.0);
    number("DockDocumentTabItemMinHeight", 32.0);
    set("DockDocumentTabItemCornerRadius", Rc::new(CornerRadius::uniform(Radius::CONTROL)));
    thickness("DockDocumentTabItemMargin", Thickness::new(2.0, 3.0, 2.0, 3.0));
    thickness("DockDocumentTabItemPadding", Thickness::new(12.0, 0.0, 8.0, 0.0));
    thickness("DockDocumentContentBorderThickness", Thickness::uniform(0.0));

    // The style classes below.
    for (key, argb) in [
        ("FerroGramClear", 0),
        ("FerroGramHover", p.card_hover),
        ("FerroGramPressed", p.accent_subtle),
        ("FerroGramCard", p.card_bg),
        ("FerroGramCardHover", mix(p.card_bg, p.accent, 0.90)),
        ("FerroGramInput", p.input_bg),
        ("FerroGramText", p.text_primary),
        ("FerroGramTextSecond", p.text_secondary),
        ("FerroGramAccent", p.accent_fill),
        ("FerroGramAccentHover", mix(p.accent_fill, 0xFFFFFFFF, 0.90)),
        ("FerroGramAccentPressed", mix(p.accent_fill, 0xFF000000, 0.88)),
        ("FerroGramAccentText", p.accent_light),
        ("FerroGramOnAccent", p.text_on_accent),
        ("FerroGramSubtle", p.accent_subtle),
        ("FerroGramSubtleHover", with_alpha(p.accent, if theme.dark { 0x47 } else { 0x33 })),
        ("FerroGramDanger", p.danger),
        ("FerroGramDangerSubtle", with_alpha(p.danger, 0x26)),
        ("FerroGramDim", 0x2E000000),
        ("FerroGramDimHover", 0x4D000000),
    ] {
        set(key, Rc::new(Palette::brush(argb)));
    }

    app.as_resource_host().notify_hosted_resources_changed(ResourcesChangedEventArgs::create());
}

/// The surfaces of a button class: at rest, under the pointer and pressed, and its text.
struct Surfaces {
    rest: &'static str,
    hover: &'static str,
    pressed: &'static str,
    text: &'static str,
}

fn button(class: &str, surfaces: Surfaces) -> ferroui_view::StyleBuilder {
    let part = |selector: Selector| {
        style(selector.template().of::<ContentPresenter>().name("PART_ContentPresenter"))
    };
    style(of::<Button>().class(class))
        .dynamic_resource(TemplatedControl::background_property(), surfaces.rest)
        .dynamic_resource(TemplatedControl::foreground_property(), surfaces.text)
        .set(TemplatedControl::border_thickness_property(), 0.0)
        .set(TemplatedControl::corner_radius_property(), Radius::CONTROL)
        .nested(
            part(nesting().pointer_over())
                .dynamic_resource(ContentPresenter::background_property(), surfaces.hover)
                .dynamic_resource(ContentPresenter::foreground_property(), surfaces.text),
        )
        .nested(
            part(nesting().pressed())
                .dynamic_resource(ContentPresenter::background_property(), surfaces.pressed)
                .dynamic_resource(ContentPresenter::foreground_property(), surfaces.text),
        )
        .nested(
            part(nesting().disabled())
                .dynamic_resource(ContentPresenter::background_property(), surfaces.rest)
                .dynamic_resource(ContentPresenter::foreground_property(), surfaces.text),
        )
        .nested(style(nesting().disabled()).set(ferroui_base::Visual::opacity_property(), 0.45))
}

fn classes() -> Vec<Ref<Style>> {
    let padding = TemplatedControl::padding_property();
    let min_height = Layoutable::min_height_property();
    vec![
        // The main action of a page.
        button(
            "main",
            Surfaces {
                rest: "FerroGramAccent",
                hover: "FerroGramAccentHover",
                pressed: "FerroGramAccentPressed",
                text: "FerroGramOnAccent",
            },
        )
        .set(padding, (18.0, 8.0))
        .set(min_height, 38.0)
        .build(),
        // Another action beside it.
        button(
            "soft",
            Surfaces {
                rest: "FerroGramSubtle",
                hover: "FerroGramSubtleHover",
                pressed: "FerroGramSubtleHover",
                text: "FerroGramAccentText",
            },
        )
        .set(padding, (16.0, 8.0))
        .set(min_height, 38.0)
        .build(),
        // An action that removes something.
        button(
            "danger",
            Surfaces {
                rest: "FerroGramDangerSubtle",
                hover: "FerroGramDangerSubtle",
                pressed: "FerroGramDangerSubtle",
                text: "FerroGramDanger",
            },
        )
        .set(padding, (16.0, 8.0))
        .set(min_height, 38.0)
        .build(),
        // An icon or a word without a surface of its own.
        button(
            "plain",
            Surfaces {
                rest: "FerroGramClear",
                hover: "FerroGramHover",
                pressed: "FerroGramPressed",
                text: "FerroGramText",
            },
        )
        .set(padding, 0.0)
        .build(),
        // A word that acts, in the colour of a link.
        button(
            "link",
            Surfaces {
                rest: "FerroGramClear",
                hover: "FerroGramSubtle",
                pressed: "FerroGramSubtleHover",
                text: "FerroGramAccentText",
            },
        )
        .set(padding, (8.0, 4.0))
        .build(),
        // A row of a list, as wide as the list.
        button(
            "row",
            Surfaces {
                rest: "FerroGramClear",
                hover: "FerroGramHover",
                pressed: "FerroGramPressed",
                text: "FerroGramText",
            },
        )
        .set(padding, 0.0)
        .set(Layoutable::horizontal_alignment_property(), HorizontalAlignment::Stretch)
        .set(ContentControl::horizontal_content_alignment_property(), HorizontalAlignment::Stretch)
        .set(ContentControl::vertical_content_alignment_property(), VerticalAlignment::Center)
        .build(),
        // A small surface in a row of choices.
        button(
            "chip",
            Surfaces {
                rest: "FerroGramCard",
                hover: "FerroGramCardHover",
                pressed: "FerroGramPressed",
                text: "FerroGramText",
            },
        )
        .set(padding, (12.0, 5.0))
        .build(),
        // A button whose surface is drawn by what is inside it; only a veil shows the pointer.
        button(
            "veil",
            Surfaces {
                rest: "FerroGramClear",
                hover: "FerroGramPressed",
                pressed: "FerroGramPressed",
                text: "FerroGramText",
            },
        )
        .set(padding, 0.0)
        .build(),
        // A round button over a picture or the chat background.
        button(
            "dim",
            Surfaces {
                rest: "FerroGramDim",
                hover: "FerroGramDimHover",
                pressed: "FerroGramDimHover",
                text: "FerroGramOnAccent",
            },
        )
        .set(padding, 0.0)
        .build(),
        // An input without a frame: its surface is drawn around it.
        style(of::<TextBox>().class("bare"))
            .dynamic_resource(TemplatedControl::background_property(), "FerroGramClear")
            .dynamic_resource(TemplatedControl::foreground_property(), "FerroGramText")
            .set(TemplatedControl::border_thickness_property(), 0.0)
            .set(min_height, 0.0)
            .nested(bare_part(nesting().pointer_over()))
            .nested(bare_part(nesting().focus()))
            // Its own button empties it, also without the focus.
            .nested(
                style(nesting().focus().template().of::<Button>().name("DeleteButton"))
                    .set(ferroui_base::Visual::is_visible_property(), false),
            )
            .build(),
        // A row of a menu with a view of its own, such as the quick reactions.
        style(of::<MenuItem>().class("own"))
            .set(padding, (2.0, 2.0))
            .nested(
                style(nesting().class(":selected").template().of::<Border>().name("LayoutRoot"))
                    .dynamic_resource(Border::background_property(), "FerroGramClear"),
            )
            // It has no icon, and takes the place of the icons of the other rows too.
            .nested(
                style(nesting().template().of::<ContentPresenter>().name("PART_HeaderPresenter"))
                    .set(Grid::column_property(), 0)
                    .set(Grid::column_span_property(), 3)
                    .set(Layoutable::horizontal_alignment_property(), HorizontalAlignment::Center),
            )
            .build(),
    ]
}

fn bare_part(selector: Selector) -> ferroui_view::StyleBuilder {
    style(selector.template().of::<Border>().name("BorderElement"))
        .dynamic_resource(Border::background_property(), "FerroGramClear")
        .dynamic_resource(Border::border_brush_property(), "FerroGramClear")
        .set(Border::border_thickness_property(), 0.0)
}
