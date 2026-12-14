//! Device identity fallback when Android's VR flags are absent during startup.

pub(crate) fn known_headset(manufacturer: &str, brand: &str, device: &str, model: &str) -> bool {
    let identity = [manufacturer.trim(), brand.trim()];
    // Dedicated headset OEMs; still match if Horizon OS exposes an older
    // compatibility model. ALVR identifies these OEMs as Oculus and Pico.
    if identity
        .iter()
        .any(|value| value.eq_ignore_ascii_case("oculus") || value.eq_ignore_ascii_case("pico"))
    {
        return true;
    }
    // A generic Meta vendor string alone is not enough to classify a device.
    identity
        .iter()
        .any(|value| value.eq_ignore_ascii_case("meta"))
        && (["eureka", "panther"]
            .iter()
            .any(|name| device.trim().eq_ignore_ascii_case(name))
            || ["Quest 3", "Quest 3S", "Meta Quest 3", "Meta Quest 3S"]
                .iter()
                .any(|name| model.trim().eq_ignore_ascii_case(name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quest_and_pico_select_openxr_even_without_android_vr_flags() {
        for (manufacturer, brand, device, model) in [
            ("Oculus", "", "eureka", "Quest 3"),
            ("Oculus", "", "hollywood", "Quest 2"),
            ("", "oculus", "eureka", ""),
            ("Meta", "", "eureka", ""),
            ("", "Meta", "", "Meta Quest 3"),
            ("Pico", "PICO", "phoenix", "A8110"),
        ] {
            assert!(known_headset(manufacturer, brand, device, model));
        }
    }

    #[test]
    fn ordinary_phones_without_vr_flags_keep_the_touch_renderer() {
        for (manufacturer, brand, device, model) in [
            ("Google", "google", "panther", "Pixel 7"),
            ("samsung", "samsung", "e3q", "Galaxy S24 Ultra"),
            ("Generic", "generic", "eureka", "Quest 3"),
            ("Meta", "", "phone", "Unknown"),
            ("", "", "", ""),
        ] {
            assert!(!known_headset(manufacturer, brand, device, model));
        }
    }
}
