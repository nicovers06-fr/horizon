use std::{ffi::c_void, ptr::NonNull};

use raw_window_handle::{AndroidDisplayHandle, AndroidNdkWindowHandle};

pub(crate) fn android_surface_target(window: NonNull<c_void>) -> wgpu::SurfaceTargetUnsafe {
    // wgpu validates that a platform display handle was provided before
    // reaching Android Vulkan, even though its backend doesn't dereference one.
    wgpu::SurfaceTargetUnsafe::RawHandle {
        raw_display_handle: Some(AndroidDisplayHandle::new().into()),
        raw_window_handle: AndroidNdkWindowHandle::new(window).into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use raw_window_handle::{RawDisplayHandle, RawWindowHandle};

    #[test]
    fn phone_surface_supplies_android_display_and_window_together() {
        let handle = NonNull::<u8>::dangling().cast();
        let target = android_surface_target(handle);
        // Inspect only the descriptor; no native API receives this test pointer.
        let wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(RawDisplayHandle::Android(_)),
            raw_window_handle: RawWindowHandle::AndroidNdk(window),
        } = target
        else {
            panic!("phone surface is missing its Android display or window");
        };
        assert_eq!(window.a_native_window, handle);
    }
}
