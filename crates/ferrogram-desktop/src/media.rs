//! The decoders of the system for videos and sound, whose frames the renderer draws without a copy.

use ferroui_base::rendering::composition::frames::FrameBudget;
use ferroui_base::rendering::composition::ICompositionGpuInterop;
use ferroui_media::MediaError;
use ferrogram_app::player::Decoder;
use std::rc::Rc;

#[cfg(target_os = "macos")]
fn decoders(interop: &dyn ICompositionGpuInterop, budget: FrameBudget) -> Result<Decoder, MediaError> {
    use ferroui_base::rendering::composition::frames::DeviceIdentity;
    let Some(device) = interop.device_luid() else {
        return Err(MediaError::new(ferroui_media::MediaErrorKind::Unsupported, "the renderer has no Metal device"));
    };
    let provider = ferroui_media_video_apple::AppleVideoProvider {
        device: DeviceIdentity::Luid(device),
        device_generation: interop.shared_context_generation(),
        budget,
    };
    Ok((Rc::new(provider), Rc::new(ferroui_media_apple::AppleTextureImporter)))
}

#[cfg(windows)]
fn decoders(interop: &dyn ICompositionGpuInterop, budget: FrameBudget) -> Result<Decoder, MediaError> {
    let frames = ferroui_media_windows::WindowsFrameProducer::from_interop(interop, budget)?;
    Ok((
        Rc::new(ferroui_media_video_windows::WindowsVideoProvider { frames }),
        Rc::new(ferroui_media_windows::NativeGlTextureImporter),
    ))
}

#[cfg(target_os = "linux")]
fn decoders(interop: &dyn ICompositionGpuInterop, budget: FrameBudget) -> Result<Decoder, MediaError> {
    let frames = ferroui_media_linux::LinuxFrameSource::from_interop(interop, budget)?;
    Ok((
        Rc::new(ferroui_media_video_linux::LinuxVideoProvider { frames }),
        Rc::new(ferroui_media_linux::NativeGlTextureImporter),
    ))
}

/// Gives the application the decoders of this computer.
pub fn install() {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    ferrogram_app::player::set_decoders(decoders);
}
