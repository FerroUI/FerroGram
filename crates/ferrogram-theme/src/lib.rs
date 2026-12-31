//! Custom WinUI 3-based FerroGram theme installer & live resource bridge.
//!
//! Layers custom Telegram-inspired Fluent 2 / WinUI 3 design tokens over:
//! - `ferroui-themes-winui::WinUITheme` (Dark, Light, High Contrast, Normal & Compact density)
//! - `ferrodock::themes::fluent::DockFluentTheme` (unified tab strips, splitters, tool headers)
//! - `ferroui-controls-treedatagrid::TreeDataGridFluentTheme` (borderless Telegram chat list + WinUI selection)
//! - `ferroui-controls-markdown::MarkdownTextBlockWinUITheme`
//! - `ferroui-controls-pdf::PdfViewWinUITheme`

pub mod palette;
pub mod tokens;

pub use palette::{ThemePalette, ThemePreset};
pub use tokens::Radius;

use ferrodock::themes::fluent::DockFluentTheme;
use ferrodock::themes::DockDensityStyle;
use ferroui_base::controls::ResourcesChangedEventArgs;
use ferroui_base::styling::Style;
use ferroui_base::{CornerRadius, Ref, Thickness};
use ferroui_controls::primitives::TemplatedControl;
use ferroui_controls::{Application, Border, Button, DensityStyle, TextBox};
use ferroui_controls_markdown::MarkdownTextBlockWinUITheme;
use ferroui_controls_pdf::PdfViewWinUITheme;
use ferroui_controls_treedatagrid::TreeDataGridFluentTheme;
use ferroui_themes_winui::WinUITheme;
use ferroui_view::prelude::*;
use std::cell::RefCell;

ferroui_base::ferro_thread_local! {
    static INSTALLED_WINUI: RefCell<Option<Ref<WinUITheme>>> = const { RefCell::new(None) };
    static INSTALLED_DOCK: RefCell<Option<Ref<DockFluentTheme>>> = const { RefCell::new(None) };
}

/// Manages installation and runtime switching of the custom WinUI 3 FerroGram theme.
pub struct FerroGramTheme;

impl FerroGramTheme {
    /// Installs WinUI 3, FerroDock, TreeDataGrid, Markdown, PDF, and custom FerroGram styles
    /// onto `app`, and applies the initial palette and density.
    pub fn install(app: &Application, preset: ThemePreset, compact: bool) {
        let winui = WinUITheme::new();
        winui.set_use_system_high_contrast(false);
        winui.set_density_style(if compact {
            DensityStyle::Compact
        } else {
            DensityStyle::Normal
        });

        let dock_theme = DockFluentTheme::new();
        dock_theme.set_density_style(if compact {
            DockDensityStyle::Compact
        } else {
            DockDensityStyle::Normal
        });

        let styles = app.styles();
        styles.add(winui.as_style());
        styles.add(dock_theme.as_style());
        styles.add(TreeDataGridFluentTheme::new().as_style());
        styles.add(MarkdownTextBlockWinUITheme::new().as_style());
        styles.add(PdfViewWinUITheme::new().as_style());

        for s in Self::custom_styles() {
            styles.add(s);
        }

        INSTALLED_WINUI.with(|slot| *slot.borrow_mut() = Some(winui));
        INSTALLED_DOCK.with(|slot| *slot.borrow_mut() = Some(dock_theme));

        Self::apply(app, preset, compact);
    }

    /// Dynamically applies a new palette preset and density to a running application.
    pub fn apply(app: &Application, preset: ThemePreset, compact: bool) {
        let p = preset.palette();

        app.set_requested_theme_variant(Some(preset.theme_variant()));

        INSTALLED_WINUI.with(|slot| {
            if let Some(winui) = slot.borrow().as_ref() {
                winui.set_density_style(if compact {
                    DensityStyle::Compact
                } else {
                    DensityStyle::Normal
                });
            }
        });
        INSTALLED_DOCK.with(|slot| {
            if let Some(dock) = slot.borrow().as_ref() {
                dock.set_density_style(if compact {
                    DockDensityStyle::Compact
                } else {
                    DockDensityStyle::Normal
                });
            }
        });

        let res = app.resources();
        let set_val = |key: &str, value: std::rc::Rc<dyn ferroui_base::AnyValue>| {
            res.set(key, Some(value));
        };
        use std::rc::Rc;

        // ── 1. WinUI 3 Core Accent & Surface Overrides ─────────────────────────────────────────
        set_val("SystemAccentColor", Rc::new(ThemePalette::color(p.accent)));
        set_val("SystemAccentColorLight1", Rc::new(ThemePalette::color(p.accent_light)));
        set_val("SystemAccentColorLight2", Rc::new(ThemePalette::color(p.accent_light)));
        set_val("SystemAccentColorLight3", Rc::new(ThemePalette::color(p.accent_light)));
        set_val("SystemAccentColorDark1", Rc::new(ThemePalette::color(p.accent_dark)));
        set_val("SystemAccentColorDark2", Rc::new(ThemePalette::color(p.accent_dark)));
        set_val("SystemAccentColorDark3", Rc::new(ThemePalette::color(p.accent_dark)));
        set_val("SolidBackgroundFillColorBase", Rc::new(ThemePalette::color(p.window_bg)));
        set_val("SolidBackgroundFillColorSecondary", Rc::new(ThemePalette::color(p.sidebar_bg)));
        set_val("SolidBackgroundFillColorTertiary", Rc::new(ThemePalette::color(p.surface_bg)));
        set_val("ApplicationPageBackgroundThemeBrush", Rc::new(ThemePalette::brush(p.window_bg)));
        set_val("NavigationViewDefaultPaneBackground", Rc::new(ThemePalette::brush(p.header_bg)));
        set_val("NavigationViewExpandedPaneBackground", Rc::new(ThemePalette::brush(p.sidebar_bg)));

        // ── 2. TreeDataGrid WinUI 3 Resource Bridge (Borderless Modern Telegram List!) ─────────
        set_val("SystemListLowColor", Rc::new(ThemePalette::color(0x00000000)));
        set_val("SystemBaseHighColor", Rc::new(ThemePalette::color(p.text_primary)));
        set_val("SystemBaseMediumLowColor", Rc::new(ThemePalette::color(p.card_hover)));
        set_val("RegionColor", Rc::new(ThemePalette::color(p.sidebar_bg)));
        // Transparent gridlines turn TreeDataGrid from a rigid spreadsheet into a sleek native chat list!
        set_val("TreeDataGridGridLinesBrush", Rc::new(ThemePalette::brush(0x00000000)));
        set_val(
            "TreeDataGridHeaderBackgroundPointerOverBrush",
            Rc::new(ThemePalette::brush(p.card_hover)),
        );
        set_val(
            "TreeDataGridHeaderBackgroundPressedBrush",
            Rc::new(ThemePalette::brush(p.accent_subtle)),
        );
        set_val(
            "TreeDataGridHeaderForegroundPointerOverBrush",
            Rc::new(ThemePalette::brush(p.text_primary)),
        );
        set_val(
            "TreeDataGridHeaderForegroundPressedBrush",
            Rc::new(ThemePalette::brush(p.text_primary)),
        );
        set_val(
            "TreeDataGridSelectedCellBackgroundBrush",
            Rc::new(ThemePalette::brush(p.selection_bg)),
        );

        // ── 3. FerroDock WinUI 3 Unified Chrome & Tab Tokens ───────────────────────────────────
        set_val("DockThemeBackgroundBrush", Rc::new(ThemePalette::brush(p.sidebar_bg)));
        set_val("DockThemeControlBackgroundBrush", Rc::new(ThemePalette::brush(p.surface_bg)));
        set_val("DockThemeBorderLowBrush", Rc::new(ThemePalette::brush(p.divider)));
        set_val("DockThemeAccentBrush", Rc::new(ThemePalette::brush(p.accent)));
        set_val("DockThemeForegroundBrush", Rc::new(ThemePalette::brush(p.text_primary)));
        set_val("DockApplicationAccentBrushLow", Rc::new(ThemePalette::brush(p.accent)));
        set_val("DockApplicationAccentBrushMed", Rc::new(ThemePalette::brush(p.accent_light)));
        set_val("DockApplicationAccentBrushHigh", Rc::new(ThemePalette::brush(p.danger)));
        set_val("DockApplicationAccentBrushIndicator", Rc::new(ThemePalette::brush(p.selection_bg)));
        set_val(
            "DockApplicationAccentForegroundBrush",
            Rc::new(ThemePalette::brush(p.text_on_accent)),
        );

        set_val("DockSurfaceWorkbenchBrush", Rc::new(ThemePalette::brush(p.window_bg)));
        set_val("DockSurfaceSidebarBrush", Rc::new(ThemePalette::brush(p.sidebar_bg)));
        set_val("DockSurfaceEditorBrush", Rc::new(ThemePalette::brush(p.window_bg)));
        set_val("DockSurfacePanelBrush", Rc::new(ThemePalette::brush(p.sidebar_bg)));
        set_val("DockSurfaceHeaderBrush", Rc::new(ThemePalette::brush(p.header_bg)));
        set_val("DockSurfaceHeaderActiveBrush", Rc::new(ThemePalette::brush(p.surface_bg)));

        set_val("DockBorderSubtleBrush", Rc::new(ThemePalette::brush(p.divider)));
        set_val("DockBorderStrongBrush", Rc::new(ThemePalette::brush(p.border_subtle)));
        set_val("DockSeparatorBrush", Rc::new(ThemePalette::brush(p.divider)));
        set_val("DockSplitterIdleBrush", Rc::new(ThemePalette::brush(p.divider)));
        set_val("DockSplitterHoverBrush", Rc::new(ThemePalette::brush(p.accent)));
        set_val("DockSplitterDragBrush", Rc::new(ThemePalette::brush(p.accent_light)));

        set_val("DockTabBackgroundBrush", Rc::new(ThemePalette::brush(0x00000000)));
        set_val("DockTabHoverBackgroundBrush", Rc::new(ThemePalette::brush(p.card_hover)));
        set_val("DockTabActiveBackgroundBrush", Rc::new(ThemePalette::brush(p.surface_elevated)));
        set_val("DockTabActiveIndicatorBrush", Rc::new(ThemePalette::brush(p.accent)));
        set_val("DockTabForegroundBrush", Rc::new(ThemePalette::brush(p.text_secondary)));
        set_val("DockTabSelectedForegroundBrush", Rc::new(ThemePalette::brush(p.text_primary)));
        set_val("DockTabActiveForegroundBrush", Rc::new(ThemePalette::brush(p.text_primary)));
        set_val("DockTabCloseHoverBackgroundBrush", Rc::new(ThemePalette::brush(p.danger)));
        set_val(
            "DockDocumentTabStripBackgroundBrush",
            Rc::new(ThemePalette::brush(p.header_bg)),
        );
        set_val(
            "DockDocumentTabSelectedForegroundBrush",
            Rc::new(ThemePalette::brush(p.text_primary)),
        );
        set_val(
            "DockDocumentTabPointerOverForegroundBrush",
            Rc::new(ThemePalette::brush(p.text_primary)),
        );
        set_val(
            "DockDocumentTabCloseSelectedForegroundBrush",
            Rc::new(ThemePalette::brush(p.text_secondary)),
        );
        set_val(
            "DockDocumentTabClosePointerOverForegroundBrush",
            Rc::new(ThemePalette::brush(p.text_primary)),
        );
        set_val("DockTargetIndicatorBrush", Rc::new(ThemePalette::brush(p.selection_bg)));

        set_val("DockChromeButtonForegroundBrush", Rc::new(ThemePalette::brush(p.text_secondary)));
        set_val("DockChromeButtonHoverBackgroundBrush", Rc::new(ThemePalette::brush(p.card_hover)));
        set_val("DockChromeButtonPressedBackgroundBrush", Rc::new(ThemePalette::brush(p.accent_subtle)));
        set_val("DockChromeButtonDangerHoverBrush", Rc::new(ThemePalette::brush(p.danger)));
        set_val("DockChromeGripBrush", Rc::new(ThemePalette::brush(0x00000000)));

        // Sleek low-profile Fluent 2 geometry for FerroDock tabs & chrome
        let tab_h = if compact { 28.0_f64 } else { 32.0_f64 };
        let header_h = if compact { 24.0_f64 } else { 26.0_f64 };
        set_val("DockCornerRadiusSmall", Rc::new(Radius::CONTROL));
        set_val("DockHeaderHeight", Rc::new(header_h));
        set_val("DockTabHeight", Rc::new(tab_h));
        set_val("DockTabHorizontalPadding", Rc::new(12.0_f64));
        set_val("DockDocumentTabItemMinHeight", Rc::new(tab_h - 4.0));
        set_val(
            "DockDocumentTabItemCornerRadius",
            Rc::new(CornerRadius::new(Radius::CONTROL, Radius::CONTROL, 0.0, 0.0)),
        );
        set_val(
            "DockDocumentTabItemMargin",
            Rc::new(Thickness::new(2.0, 3.0, 2.0, 0.0)),
        );
        set_val(
            "DockDocumentTabItemPadding",
            Rc::new(Thickness::new(11.0, 0.0, 9.0, 0.0)),
        );
        set_val("DockDocumentContentBorderBrush", Rc::new(ThemePalette::brush(p.divider)));
        set_val(
            "DockDocumentContentBorderThickness",
            Rc::new(Thickness::new(0.0, 1.0, 0.0, 0.0)),
        );

        // ── 4. FerroGram Semantic Brushes (for DynamicResource & style classes) ────────────────
        set_val("FerroGramWindowBrush", Rc::new(ThemePalette::brush(p.window_bg)));
        set_val("FerroGramSidebarBrush", Rc::new(ThemePalette::brush(p.sidebar_bg)));
        set_val("FerroGramSurfaceBrush", Rc::new(ThemePalette::brush(p.surface_bg)));
        set_val("FerroGramCardBrush", Rc::new(ThemePalette::brush(p.card_bg)));
        set_val("FerroGramCardHoverBrush", Rc::new(ThemePalette::brush(p.card_hover)));
        set_val("FerroGramHeaderBrush", Rc::new(ThemePalette::brush(p.header_bg)));
        set_val("FerroGramInputBrush", Rc::new(ThemePalette::brush(p.input_bg)));
        set_val("FerroGramBorderBrush", Rc::new(ThemePalette::brush(p.border_subtle)));
        set_val("FerroGramAccentBrush", Rc::new(ThemePalette::brush(p.accent)));
        set_val("FerroGramAccentSubtleBrush", Rc::new(ThemePalette::brush(p.accent_subtle)));
        set_val("FerroGramTextPrimaryBrush", Rc::new(ThemePalette::brush(p.text_primary)));
        set_val("FerroGramTextSecondaryBrush", Rc::new(ThemePalette::brush(p.text_secondary)));
        set_val("FerroGramTextOnAccentBrush", Rc::new(ThemePalette::brush(p.text_on_accent)));
        set_val("FerroGramDangerBrush", Rc::new(ThemePalette::brush(p.danger)));
        set_val("FerroGramCodeBgBrush", Rc::new(ThemePalette::brush(p.code_bg)));

        app.as_resource_host()
            .notify_hosted_resources_changed(ResourcesChangedEventArgs::create());
    }

    /// Reusable declarative WinUI 3 Fluent 2 style classes with unified 6px control & 8px surface geometry.
    fn custom_styles() -> Vec<Ref<Style>> {
        vec![
            // Primary WinUI 3 accent button (crisp 6px Fluent 2 geometry, zero oval distortion)
            style(of::<Button>().class("fg-accent"))
                .dynamic_resource(TemplatedControl::background_property(), "FerroGramAccentBrush")
                .dynamic_resource(TemplatedControl::foreground_property(), "FerroGramTextOnAccentBrush")
                .set(TemplatedControl::corner_radius_property(), Radius::CONTROL)
                .set(TemplatedControl::border_thickness_property(), 0.0)
                .nested(
                    style(nesting().pointer_over())
                        .set(ferroui_base::Visual::opacity_property(), 0.90),
                )
                .nested(
                    style(nesting().pressed())
                        .set(ferroui_base::Visual::opacity_property(), 0.80),
                )
                .build(),
            // Primary CTA button alias unified onto the exact same crisp 6px WinUI 3 Fluent geometry
            style(of::<Button>().class("fg-accent-pill"))
                .dynamic_resource(TemplatedControl::background_property(), "FerroGramAccentBrush")
                .dynamic_resource(TemplatedControl::foreground_property(), "FerroGramTextOnAccentBrush")
                .set(TemplatedControl::corner_radius_property(), Radius::CONTROL)
                .set(TemplatedControl::border_thickness_property(), 0.0)
                .nested(
                    style(nesting().pointer_over())
                        .set(ferroui_base::Visual::opacity_property(), 0.90),
                )
                .nested(
                    style(nesting().pressed())
                        .set(ferroui_base::Visual::opacity_property(), 0.80),
                )
                .build(),
            // Subtle ghost / toolbar icon button (6px Fluent hover surface)
            style(of::<Button>().class("fg-ghost"))
                .set(
                    TemplatedControl::background_property(),
                    ThemePalette::color(0x00000000),
                )
                .dynamic_resource(TemplatedControl::foreground_property(), "FerroGramTextPrimaryBrush")
                .set(TemplatedControl::corner_radius_property(), Radius::CONTROL)
                .set(TemplatedControl::border_thickness_property(), 0.0)
                .nested(
                    style(nesting().pointer_over())
                        .dynamic_resource(TemplatedControl::background_property(), "FerroGramCardHoverBrush"),
                )
                .nested(
                    style(nesting().pressed())
                        .dynamic_resource(TemplatedControl::background_property(), "FerroGramAccentSubtleBrush"),
                )
                .build(),
            // Secondary WinUI 3 control button / filter chip / reaction button (crisp 6px)
            style(of::<Button>().class("fg-pill"))
                .dynamic_resource(TemplatedControl::background_property(), "FerroGramCardBrush")
                .dynamic_resource(TemplatedControl::border_brush_property(), "FerroGramBorderBrush")
                .dynamic_resource(TemplatedControl::foreground_property(), "FerroGramTextPrimaryBrush")
                .set(TemplatedControl::border_thickness_property(), 1.0)
                .set(TemplatedControl::corner_radius_property(), Radius::CONTROL)
                .nested(
                    style(nesting().pointer_over())
                        .dynamic_resource(TemplatedControl::background_property(), "FerroGramCardHoverBrush"),
                )
                .nested(
                    style(nesting().pressed())
                        .dynamic_resource(TemplatedControl::background_property(), "FerroGramAccentSubtleBrush"),
                )
                .build(),
            // Selected control / active chip / active segmented item (crisp 6px)
            style(of::<Button>().class("fg-pill-active"))
                .dynamic_resource(TemplatedControl::background_property(), "FerroGramAccentSubtleBrush")
                .dynamic_resource(TemplatedControl::border_brush_property(), "FerroGramAccentBrush")
                .dynamic_resource(TemplatedControl::foreground_property(), "FerroGramTextPrimaryBrush")
                .set(TemplatedControl::border_thickness_property(), 1.0)
                .set(TemplatedControl::corner_radius_property(), Radius::CONTROL)
                .build(),
            // Elevated Fluent 2 card surface (8px)
            style(of::<Border>().class("fg-card"))
                .dynamic_resource(Border::background_property(), "FerroGramCardBrush")
                .dynamic_resource(Border::border_brush_property(), "FerroGramBorderBrush")
                .set(Border::border_thickness_property(), 1.0)
                .set(Border::corner_radius_property(), Radius::SURFACE)
                .build(),
            // Unified WinUI 3 TextBox input (6px)
            style(of::<TextBox>().class("fg-input"))
                .dynamic_resource(TemplatedControl::background_property(), "FerroGramInputBrush")
                .dynamic_resource(TemplatedControl::border_brush_property(), "FerroGramBorderBrush")
                .dynamic_resource(TemplatedControl::foreground_property(), "FerroGramTextPrimaryBrush")
                .set(TemplatedControl::corner_radius_property(), Radius::CONTROL)
                .set(TemplatedControl::border_thickness_property(), 1.0)
                .build(),
            // Unified WinUI 3 search TextBox (6px)
            style(of::<TextBox>().class("fg-search"))
                .dynamic_resource(TemplatedControl::background_property(), "FerroGramInputBrush")
                .dynamic_resource(TemplatedControl::border_brush_property(), "FerroGramBorderBrush")
                .dynamic_resource(TemplatedControl::foreground_property(), "FerroGramTextPrimaryBrush")
                .set(TemplatedControl::corner_radius_property(), Radius::CONTROL)
                .set(TemplatedControl::border_thickness_property(), 1.0)
                .build(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_five_theme_presets_roundtrip_and_expose_valid_palettes() {
        for preset in ThemePreset::ALL {
            let p = preset.palette();
            assert_eq!(p.preset, preset);
            assert_ne!(p.window_bg, p.text_primary);
            assert_ne!(p.bubble_in_bg, p.accent);
            assert_eq!(ThemePreset::from_name(preset.short_name()), Some(preset));
        }
        assert!(!ThemePreset::DaylightMica.is_dark());
        assert!(ThemePreset::TelegramCobalt.is_dark());
        assert_eq!(ThemePreset::TelegramCobalt.next(), ThemePreset::DaylightMica);
    }
}
