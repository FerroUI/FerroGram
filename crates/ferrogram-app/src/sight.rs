//! What the eyes need: the contrast and the size of text, from the system and from the settings here.

use ferroui_base::input::platform::PlatformHotkeyConfiguration;
use ferroui_base::input::PointerType;
use ferroui_base::platform::{
    scaled_font_size, IPlatformAccessibilitySettings, IPlatformSettings, PlatformAccessibilityValues, PlatformColorValues,
    PlatformContrast, ThermalState,
};
use ferroui_base::reactive::{Disposable, IDisposable};
use ferroui_base::utilities::HandlerList;
use ferroui_base::{FerroLocator, LocatorExtensions, Size};
use ferroui_controls::AppBuilder;
use ferroui_view::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// The settings of the system. The size of text that was chosen here comes on top of its own.
struct Sight {
    system: Rc<dyn IPlatformSettings>,
    /// Where the system tells what the eyes need.
    reading: Option<Rc<dyn IPlatformAccessibilitySettings>>,
    size: Cell<f64>,
    resized: Rc<HandlerList<dyn Fn()>>,
}

impl Sight {
    fn new(system: Rc<dyn IPlatformSettings>, reading: Option<Rc<dyn IPlatformAccessibilitySettings>>) -> Rc<Self> {
        Rc::new(Self { system, reading, size: Cell::new(1.0), resized: Rc::new(HandlerList::new()) })
    }

    fn resize(&self, size: f64) {
        if self.size.replace(size) != size {
            for (_, handler) in self.resized.snapshot().iter() {
                handler();
            }
        }
    }

    fn wants_contrast(&self) -> bool {
        let settings: &dyn IPlatformAccessibilitySettings = self;
        settings.contrast() != PlatformContrast::Normal
    }
}

impl IPlatformAccessibilitySettings for Sight {
    fn get_accessibility_values(&self) -> PlatformAccessibilityValues {
        let values = self.reading.as_ref().map_or(PlatformAccessibilityValues::DEFAULT, |reading| reading.get_accessibility_values());
        PlatformAccessibilityValues { text_scale_factor: values.text_scale_factor * self.size.get(), ..values }
    }

    /// The system has a curve of its own. What was chosen here follows that of WinUI.
    fn text_scale(&self, font_size: f64) -> f64 {
        let size = self.reading.as_ref().map_or(font_size, |reading| reading.text_scale(font_size));
        scaled_font_size(size, self.size.get())
    }
}

impl IPlatformSettings for Sight {
    fn get_tap_size(&self, type_: PointerType) -> Size {
        self.system.get_tap_size(type_)
    }

    fn get_double_tap_size(&self, type_: PointerType) -> Size {
        self.system.get_double_tap_size(type_)
    }

    fn get_double_tap_time(&self, type_: PointerType) -> Duration {
        self.system.get_double_tap_time(type_)
    }

    fn hold_wait_duration(&self) -> Duration {
        self.system.hold_wait_duration()
    }

    fn hotkey_configuration(&self) -> Rc<PlatformHotkeyConfiguration> {
        self.system.hotkey_configuration()
    }

    fn preferred_application_language(&self) -> String {
        self.system.preferred_application_language()
    }

    fn preferred_application_language_changed(&self, handler: Rc<dyn Fn()>) -> Rc<dyn IDisposable> {
        self.system.preferred_application_language_changed(handler)
    }

    fn animations_enabled(&self) -> bool {
        self.system.animations_enabled()
    }

    fn transparency_enabled(&self) -> bool {
        self.system.transparency_enabled()
    }

    fn accessibility_settings_changed(&self, handler: Rc<dyn Fn()>) -> Rc<dyn IDisposable> {
        let system = match &self.reading {
            Some(reading) => reading.accessibility_settings_changed(handler.clone()),
            None => self.system.accessibility_settings_changed(handler.clone()),
        };
        let token = self.resized.add(handler);
        let resized = self.resized.clone();
        Disposable::create(move || {
            system.dispose();
            resized.remove(token);
        })
    }

    fn get_color_values(&self) -> PlatformColorValues {
        self.system.get_color_values()
    }

    fn color_values_changed(&self, handler: Rc<dyn Fn(&PlatformColorValues)>) -> Rc<dyn IDisposable> {
        self.system.color_values_changed(handler)
    }

    fn energy_saver_enabled(&self) -> bool {
        self.system.energy_saver_enabled()
    }

    fn energy_saver_changed(&self, handler: Rc<dyn Fn()>) -> Rc<dyn IDisposable> {
        self.system.energy_saver_changed(handler)
    }

    fn thermal_state(&self) -> ThermalState {
        self.system.thermal_state()
    }

    fn thermal_state_changed(&self, handler: Rc<dyn Fn(ThermalState)>) -> Rc<dyn IDisposable> {
        self.system.thermal_state_changed(handler)
    }
}

/// Lets the text and the colours follow the system. Call it after what registers the settings of the
/// system for the eyes, and before there is a window.
pub fn configure_sight(builder: AppBuilder) -> AppBuilder {
    builder.with_controls_text_scaling().after_platform_services_setup(|_| {
        let Some(system) = FerroLocator::current().get_service::<dyn IPlatformSettings>() else { return };
        let sight = Sight::new(system, <dyn IPlatformAccessibilitySettings>::current());
        let services = FerroLocator::current_mutable();
        services.bind::<Sight>().to_constant(sight.clone());
        services.bind::<dyn IPlatformSettings>().to_constant(sight.clone());
        services.bind::<dyn IPlatformAccessibilitySettings>().to_constant(sight);
    })
}

/// The interface follows the system and what was chosen here.
pub(crate) fn follow() {
    let Some(sight) = FerroLocator::current().get_service::<Sight>() else { return };
    let weak = Rc::downgrade(&sight);
    let look = move || {
        let Some(sight) = weak.upgrade() else { return };
        crate::common::ui().system_contrast.set_if_changed(sight.wants_contrast());
        ferrogram_controls::reading::set_factor(sight.get_accessibility_values().text_scale_factor);
    };
    look();
    let changes = sight.accessibility_settings_changed(Rc::new(look));
    on_cleanup(move || changes.dispose());
    effect(move || sight.resize(crate::common::client().settings.with(|settings| f64::from(settings.interface_size) / 100.0)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// A system with larger text than usual.
    struct Large;

    impl IPlatformSettings for Large {
        fn get_tap_size(&self, _: PointerType) -> Size {
            Size::new(4.0, 4.0)
        }
        fn get_double_tap_size(&self, _: PointerType) -> Size {
            Size::new(4.0, 4.0)
        }
        fn get_double_tap_time(&self, _: PointerType) -> Duration {
            Duration::from_millis(500)
        }
        fn hold_wait_duration(&self) -> Duration {
            Duration::from_millis(300)
        }
        fn hotkey_configuration(&self) -> Rc<PlatformHotkeyConfiguration> {
            Rc::new(PlatformHotkeyConfiguration::new(ferroui_base::input::KeyModifiers::CONTROL))
        }
        fn preferred_application_language(&self) -> String {
            "en".into()
        }
        fn preferred_application_language_changed(&self, _: Rc<dyn Fn()>) -> Rc<dyn IDisposable> {
            Disposable::empty()
        }
        fn get_color_values(&self) -> PlatformColorValues {
            PlatformColorValues::new()
        }
        fn color_values_changed(&self, _: Rc<dyn Fn(&PlatformColorValues)>) -> Rc<dyn IDisposable> {
            Disposable::empty()
        }
    }

    impl IPlatformAccessibilitySettings for Large {
        fn get_accessibility_values(&self) -> PlatformAccessibilityValues {
            PlatformAccessibilityValues { text_scale_factor: 1.5, contrast: PlatformContrast::More, ..PlatformAccessibilityValues::DEFAULT }
        }
        fn text_scale(&self, font_size: f64) -> f64 {
            font_size * 1.5
        }
    }

    #[test]
    fn the_size_chosen_here_comes_on_top_of_that_of_the_system() {
        let system = Rc::new(Large);
        let sight = Sight::new(system.clone(), Some(system));
        assert!(sight.wants_contrast());
        assert_eq!(sight.text_scale(14.0), 21.0);
        let told = Rc::new(RefCell::new(Vec::new()));
        let (weak, list) = (Rc::downgrade(&sight), told.clone());
        let changes = sight.accessibility_settings_changed(Rc::new(move || {
            list.borrow_mut().push(weak.upgrade().unwrap().get_accessibility_values().text_scale_factor);
        }));
        sight.resize(2.0);
        sight.resize(2.0);
        assert_eq!(*told.borrow(), [3.0]);
        assert!(sight.text_scale(14.0) > 21.0);
        changes.dispose();
        sight.resize(1.0);
        assert_eq!(told.borrow().len(), 1);
    }

    #[test]
    fn a_system_that_tells_nothing_has_usual_text() {
        let sight = Sight::new(Rc::new(Large), None);
        assert!(!sight.wants_contrast());
        assert_eq!(sight.text_scale(14.0), 14.0);
        sight.resize(1.3);
        assert!((1.1..1.5).contains(&(sight.text_scale(14.0) / 14.0)));
    }
}
