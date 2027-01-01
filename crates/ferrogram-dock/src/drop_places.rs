//! Where a dragged tab can be put. The whole group of tabs is the target: each edge splits it, the
//! middle adds the tab to it, and the half that would be taken lights up.

use ferrodock::controls::{DockTarget, DragPreviewControl};
use ferrodock::settings::DockProperties;
use ferrodock_model::core::DockOperation;
use ferrogram_theme::{with_alpha, Palette};
use ferroui_base::styling::{ControlTheme, Setter};
use ferroui_base::controls::NameScopeRef;
use ferroui_base::{CornerRadius, Ref, Thickness};
use ferroui_controls::primitives::TemplatedControl;
use ferroui_controls::templates::{FuncControlTemplate, IControlTemplate};
use ferroui_controls::{Border, ColumnDefinitions, Control, Grid, Panel, RowDefinitions};
use std::rc::Rc;

/// What the docking library looks for in the template: the name, the operation, and the rows and
/// columns with how many of them it takes.
type Part = (&'static str, DockOperation, [i32; 4]);

/// The half that is taken.
const SHOWN: [Part; 5] = [
    ("PART_TopIndicator", DockOperation::Top, [0, 1, 0, 2]),
    ("PART_BottomIndicator", DockOperation::Bottom, [1, 1, 0, 2]),
    ("PART_LeftIndicator", DockOperation::Left, [0, 2, 0, 1]),
    ("PART_RightIndicator", DockOperation::Right, [0, 2, 1, 1]),
    ("PART_CenterIndicator", DockOperation::Fill, [0, 2, 0, 2]),
];

/// The part the pointer has to be in for it.
const AIMED: [Part; 5] = [
    ("PART_TopSelector", DockOperation::Top, [0, 1, 1, 1]),
    ("PART_BottomSelector", DockOperation::Bottom, [2, 1, 1, 1]),
    ("PART_LeftSelector", DockOperation::Left, [0, 3, 0, 1]),
    ("PART_RightSelector", DockOperation::Right, [0, 3, 2, 1]),
    ("PART_CenterSelector", DockOperation::Fill, [1, 1, 1, 1]),
];

fn grid(lengths: &str) -> Ref<Grid> {
    let grid = Grid::new();
    grid.set_row_definitions(RowDefinitions::parse(lengths).expect("the rows are valid"));
    grid.set_column_definitions(ColumnDefinitions::parse(lengths).expect("the columns are valid"));
    grid
}

fn place(grid: &Grid, scope: &NameScopeRef, part: Part, control: Ref<Control>) {
    let (name, operation, [row, rows, column, columns]) = part;
    Grid::set_row(&control, row);
    Grid::set_row_span(&control, rows);
    Grid::set_column(&control, column);
    Grid::set_column_span(&control, columns);
    DockProperties::set_indicator_dock_operation(&control, operation);
    scope.register(name, control.clone().upcast());
    grid.children().add(control);
}

fn template(build: impl Fn(&NameScopeRef) -> Ref<Control> + 'static) -> Rc<Setter> {
    let template: Rc<dyn IControlTemplate> = FuncControlTemplate::new(move |_, scope| build(scope));
    Setter::new(TemplatedControl::template_property(), Some(template))
}

/// The look of the places, in the accent of the application.
pub fn places(accent: u32) -> Ref<ControlTheme> {
    let template = template(move |scope| {
        let shown = grid("*,*");
        for part in SHOWN {
            let half = Border::new();
            half.set_margin(Thickness::uniform(6.0));
            half.set_corner_radius(CornerRadius::uniform(10.0));
            half.set_border_thickness(Thickness::uniform(2.0));
            half.set_border_brush(Some(Palette::brush(accent).into()));
            half.set_background(Some(Palette::brush(with_alpha(accent, 0x70)).into()));
            half.set_opacity(0.0);
            place(&shown, scope, part, half.upcast());
        }
        let aimed = grid("*,2*,*");
        for part in AIMED {
            place(&aimed, scope, part, Panel::new().upcast());
        }
        let layers = Panel::new();
        layers.children().add(shown);
        layers.children().add(aimed);
        layers.upcast()
    });
    ControlTheme::with_setters(DockTarget::TYPE, [template])
}

/// In a page the application itself shows what is dragged, beside the pointer.
pub fn no_preview() -> Ref<ControlTheme> {
    let nothing = template(|_| {
        let nothing = Panel::new();
        nothing.set_is_visible(false);
        nothing.upcast()
    });
    ControlTheme::with_setters(DragPreviewControl::TYPE, [nothing])
}
