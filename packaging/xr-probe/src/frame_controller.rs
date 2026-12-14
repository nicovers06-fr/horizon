//! Steam Frame's native OpenXR profile (the standard Touch mapping remains).
use openxr as xr;

const EXTENSION: &[u8] = c"XR_VALVE_frame_controller_interaction".to_bytes_with_nul();
pub(crate) const PROFILE: &str = "/interaction_profiles/valve/frame_controller_valve";
pub(crate) const TRIGGER: &str = "/input/trigger/click";
pub(crate) const INVENTORY: &str = "/user/hand/left/input/dpad_down/click";
pub(crate) const PAUSE: &str = "/user/hand/left/input/view/click";

pub(crate) fn enable(available: &xr::ExtensionSet, enabled: &mut xr::ExtensionSet) -> bool {
    if !available.other.iter().any(|name| name == EXTENSION) {
        return false;
    }
    enabled.other.push(EXTENSION.to_vec());
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_profile_is_opt_in_only_when_runtime_advertises_exact_extension() {
        let near: xr::ExtensionSet =
            [c"XR_VALVE_frame_controller_interaction_extra".to_bytes_with_nul()]
                .into_iter()
                .collect();
        let mut requested = xr::ExtensionSet::default();
        assert!(!enable(&near, &mut requested));
        assert!(requested.other.is_empty());
        let runtime: xr::ExtensionSet = [EXTENSION].into_iter().collect();
        assert!(enable(&runtime, &mut requested));
        assert_eq!(requested.other, [EXTENSION]);
    }
}
